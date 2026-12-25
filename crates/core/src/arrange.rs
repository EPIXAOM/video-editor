//! คำสั่งที่เลื่อนหลายคลิปพร้อมกัน: Ripple, Insert, Overwrite, Paste และย้ายหลายคลิป
//! ทุกคำสั่งเลื่อนคลิปทุก track เท่ากัน หรือไม่เลื่อนเลย ภาพกับเสียงที่ลิงก์กันจึงไม่เหลื่อม

use crate::edit::{
    Edge, Group, PasteItem, is_free, locked_error, put_group, shift, split, take_group,
    without_motion,
};
use crate::timeline::{
    Clip, ClipId, Frame, NORMAL_SPEED, SPEED_RANGE, Track, TrackKind, at_normal, full_volume,
};
use crate::transform::Transform;
use crate::transition::Transitions;
use crate::{EditError, Project, Ticks};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

fn is_still(project: &Project, clip: &Clip) -> bool {
    project.source_of(clip).is_ok_and(|s| s.is_still())
}

/// ส่วนของคลิปที่เหลือเมื่อเอาช่วง [a, b) ออก ส่วนซ้ายใช้ id เดิม
pub(crate) fn cut_out(project: &Project, clip: &Clip, a: Frame, b: Frame) -> [Option<Clip>; 2] {
    let rate = project.settings.frame_rate;
    let left = (clip.start < a).then(|| Clip {
        duration: a.min(clip.end()) - clip.start,
        // ขอบใหม่ไม่ใช่ขอบเดิม จึงไม่มี Transition
        transitions: Transitions {
            end: None,
            ..clip.transitions.clone()
        },
        text: without_motion(clip, Edge::End),
        ..clip.clone()
    });
    let right = (clip.end() > b).then(|| {
        let start = b.max(clip.start);
        let skipped = start - clip.start;
        let source_in = if is_still(project, clip) {
            clip.source_in
        } else {
            Ticks(clip.source_in.0 + clip.source_span(skipped, rate).0)
        };
        let mut right = Clip {
            id: if left.is_some() {
                Uuid::new_v4()
            } else {
                clip.id
            },
            start,
            duration: clip.end() - start,
            source_in,
            transitions: Transitions {
                start: None,
                ..clip.transitions.clone()
            },
            text: without_motion(clip, Edge::Start),
            ..clip.clone()
        };
        right.shift_keyframes(skipped);
        right
    });
    [left, right]
}

fn put_each(tracks: &mut [Track], clips: impl IntoIterator<Item = (usize, Clip)>) {
    for (index, clip) in clips {
        tracks[index].clips.push(clip);
        tracks[index].sort();
    }
}

/// ล้างช่วง [a, b) ใน track ที่ระบุ ถ้าคลิปที่ลิงก์กันอยู่นอก track เหล่านั้น ลิงก์จะถูกยกเลิก
fn clear_range(
    project: &mut Project,
    targets: &HashSet<usize>,
    a: Frame,
    b: Frame,
) -> Result<(), EditError> {
    let affected: Vec<ClipId> = targets
        .iter()
        .flat_map(|i| &project.tracks[*i].clips)
        .filter(|c| c.overlaps(a, b))
        .map(|c| c.id)
        .collect();
    for id in affected {
        if !project.find_clip(id).is_some_and(|c| c.overlaps(a, b)) {
            continue;
        }
        let group = take_group(project, id)?;
        let whole = group.iter().all(|(i, _)| targets.contains(i));
        // ภาพกับเสียงแทร็กอื่นที่ไม่ถูกทับยังลิงก์กันต่อ
        let kept = group.iter().filter(|(i, _)| !targets.contains(i)).count();
        let links = [Uuid::new_v4(), Uuid::new_v4()];
        let mut pieces = Vec::new();
        for (index, clip) in group {
            if !targets.contains(&index) {
                let link = clip.link.filter(|_| kept > 1);
                pieces.push((index, Clip { link, ..clip }));
                continue;
            }
            for (side, piece) in cut_out(project, &clip, a, b).into_iter().enumerate() {
                if let Some(mut piece) = piece {
                    piece.link = clip.link.filter(|_| whole).map(|_| links[side]);
                    pieces.push((index, piece));
                }
            }
        }
        put_each(&mut project.tracks, pieces);
    }
    Ok(())
}

/// ปิดช่วงที่ว่างทุก track ภายใน [a, b) ช่วงที่ปิดไม่ได้เพราะ track ที่ล็อกจะคงไว้
fn close_empty(tracks: &mut [Track], a: Frame, b: Frame) {
    let mut used: Vec<(Frame, Frame)> = tracks
        .iter()
        .flat_map(|t| &t.clips)
        .filter(|c| c.overlaps(a, b))
        .map(|c| (c.start.max(a), c.end().min(b)))
        .collect();
    used.sort_unstable();
    let mut empty = Vec::new();
    let mut position = a;
    for (start, end) in used {
        if start > position {
            empty.push((position, start));
        }
        position = position.max(end);
    }
    if position < b {
        empty.push((position, b));
    }
    // จากขวาไปซ้าย ตำแหน่งของช่วงที่ยังไม่ปิดจึงไม่เปลี่ยน
    for (start, end) in empty.into_iter().rev() {
        let mut moved = tracks.to_vec();
        if shift(&mut moved, end, start - end).is_ok() {
            tracks.clone_from_slice(&moved);
        }
    }
}

pub(crate) fn ripple_delete(project: &mut Project, ids: &[ClipId]) -> Result<(), EditError> {
    let mut ranges = Vec::new();
    for &id in ids {
        if project.find_clip(id).is_some() {
            let group = take_group(project, id)?;
            ranges.push((group[0].1.start, group[0].1.end()));
        }
    }
    if ranges.is_empty() {
        return Err(EditError::UnknownClip(
            ids.first().copied().unwrap_or_default(),
        ));
    }
    ranges.sort_unstable();
    for (start, end) in ranges.into_iter().rev() {
        close_empty(&mut project.tracks, start, end);
    }
    Ok(())
}

pub(crate) fn ripple_trim(
    project: &mut Project,
    id: ClipId,
    edge: Edge,
    to: Frame,
) -> Result<(), EditError> {
    let rate = project.settings.frame_rate;
    let mut group = take_group(project, id)?;
    let clip = group[0].1.clone();
    let source = project.source_of(&clip)?;
    let still = source.is_still();
    let (source_in, duration, cut) = match edge {
        Edge::End => {
            let most = source.available(clip.source_in, clip.speed, rate);
            (clip.source_in, (to - clip.start).min(most).max(1), 0)
        }
        Edge::Start => {
            // ตัดหัวออก d เฟรม ค่าติดลบคือดึงเนื้อหาที่เคยตัดไว้กลับมา
            let earliest = if still {
                Frame::MIN / 4
            } else {
                -rate.frames(at_normal(clip.source_in, clip.speed))
            };
            let cut = (to - clip.start).clamp(earliest, clip.duration - 1);
            let source_in = if still {
                clip.source_in
            } else {
                Ticks((clip.source_in.0 + clip.source_span(cut, rate).0).max(0))
            };
            let most = source.available(source_in, clip.speed, rate);
            (source_in, (clip.duration - cut).min(most).max(1), cut)
        }
    };
    // เร็วมากจนเนื้อหาที่เหลือไม่ถึงหนึ่งเฟรม
    if duration > source.available(source_in, clip.speed, rate) {
        return Err(EditError::DoesNotFit(clip.media_id));
    }
    let (old_end, new_end) = (clip.end(), clip.start + duration);
    if new_end > old_end {
        shift(&mut project.tracks, old_end, new_end - old_end)?;
    }
    for (_, member) in &mut group {
        member.source_in = source_in;
        member.duration = duration;
        // Keyframe ติดอยู่กับเนื้อหา ไม่ใช่กับขอบคลิป
        member.shift_keyframes(cut);
    }
    if !is_free(&project.tracks, &group, clip.start) {
        return Err(locked_error(&project.tracks));
    }
    put_group(&mut project.tracks, group, clip.start);
    if new_end < old_end {
        close_empty(&mut project.tracks, new_end, old_end);
    }
    Ok(())
}

pub(crate) fn move_clips(
    project: &mut Project,
    ids: &[ClipId],
    by: Frame,
) -> Result<(), EditError> {
    let mut groups: Vec<Group> = Vec::new();
    for &id in ids {
        if project.find_clip(id).is_some() {
            groups.push(take_group(project, id)?);
        }
    }
    let earliest = groups.iter().map(|g| g[0].1.start).min();
    let earliest = earliest.ok_or(EditError::UnknownClip(
        ids.first().copied().unwrap_or_default(),
    ))?;
    // ไม่เลื่อนเลยเวลา 0 แต่ยังรักษาระยะห่างระหว่างคลิป
    let by = by.max(-earliest);
    for group in groups {
        let start = group[0].1.start + by;
        if !is_free(&project.tracks, &group, start) {
            return Err(EditError::Occupied);
        }
        put_group(&mut project.tracks, group, start);
    }
    Ok(())
}

/// วางชุดคลิปที่ `at` แบบแทรก (ดันทุก track) หรือแบบทับ (เฉพาะ track ที่วาง)
pub(crate) fn paste(
    project: &mut Project,
    items: &[PasteItem],
    at: Frame,
    insert: bool,
) -> Result<(), EditError> {
    let rate = project.settings.frame_rate;
    let mut placed: Vec<(usize, Clip)> = Vec::new();
    let mut links: HashMap<Uuid, Uuid> = HashMap::new();
    for item in items {
        let index = project
            .tracks
            .iter()
            .position(|t| t.id == item.track)
            .ok_or(EditError::UnknownTrack(item.track))?;
        let track = &project.tracks[index];
        if track.locked {
            return Err(EditError::Locked(track.id));
        }
        let source = project.source(item.media, item.text.is_some())?;
        let text_ok = item.text.as_ref().is_none_or(|t| t.check());
        let visual = track.kind == TrackKind::Visual;
        if !source.fits(track.kind, item.sound)
            || !text_ok
            || !crate::timeline::visuals_ok(&item.transform, &item.effects, &item.transitions)
        {
            return Err(EditError::WrongTrack);
        }
        let speed_ok =
            SPEED_RANGE.contains(&item.speed) && (!source.is_still() || item.speed == NORMAL_SPEED);
        let fits = item.duration <= source.available(item.source_in, item.speed, rate);
        if item.duration < 1 || item.offset < 0 || item.source_in < Ticks(0) || !fits || !speed_ok {
            return Err(EditError::DoesNotFit(item.media));
        }
        let link = item
            .link
            .map(|old| *links.entry(old).or_insert_with(Uuid::new_v4));
        let clip = Clip {
            id: Uuid::new_v4(),
            media_id: if item.text.is_some() {
                Uuid::nil()
            } else {
                item.media
            },
            sound: item.sound,
            text: item.text.clone(),
            start: at + item.offset,
            duration: item.duration,
            source_in: item.source_in,
            speed: item.speed,
            // ข้อความไม่มีเสียงให้ลิงก์
            link: link.filter(|_| item.text.is_none()),
            // คลิปเสียงไม่มีค่าภาพ
            transform: if visual {
                item.transform.clone()
            } else {
                Transform::default()
            },
            effects: if visual {
                item.effects.clone()
            } else {
                Vec::new()
            },
            transitions: if visual || item.transitions.for_audio() {
                item.transitions.clone()
            } else {
                Transitions::default()
            },
            volume: if visual {
                full_volume()
            } else {
                item.volume.clone()
            },
        };
        if !clip.values_ok(!visual) {
            return Err(EditError::WrongTrack);
        }
        placed.push((index, clip));
    }
    let Some(span) = placed.iter().map(|(_, c)| c.end() - at).max() else {
        return Err(EditError::NoChange);
    };
    if insert {
        split(project, at, &[])?;
        shift(&mut project.tracks, at, span)?;
    } else {
        // ภาพและเสียงที่วางช่วงเดียวกันล้างพร้อมกัน คลิปเดิมที่ลิงก์กันใน track เหล่านั้นจึงยังลิงก์กัน
        let mut ranges: HashMap<(Frame, Frame), HashSet<usize>> = HashMap::new();
        for (index, clip) in &placed {
            ranges
                .entry((clip.start, clip.end()))
                .or_default()
                .insert(*index);
        }
        for ((start, end), targets) in ranges {
            clear_range(project, &targets, start, end)?;
        }
    }
    for (index, clip) in &placed {
        if !project.tracks[*index].is_free(clip.start, clip.end()) {
            return Err(locked_error(&project.tracks));
        }
    }
    put_each(&mut project.tracks, placed);
    Ok(())
}

/// ความยาวเปลี่ยนตามความเร็วเพื่อให้ใช้เนื้อหาช่วงเดิม แล้วยืดหรือหดแบบ Ripple
/// จึงเป็นกฎเดียวกับ Ripple Trim ภาพกับเสียงที่ลิงก์กันเปลี่ยนพร้อมกัน ภาพนิ่งถูกข้าม
pub(crate) fn set_speed(
    project: &mut Project,
    ids: &[ClipId],
    speed: u32,
) -> Result<(), EditError> {
    if !SPEED_RANGE.contains(&speed) {
        return Err(EditError::BadSpeed);
    }
    let mut chosen: Vec<Clip> = ids
        .iter()
        .filter_map(|id| project.find_clip(*id))
        .filter(|c| !is_still(project, c))
        .cloned()
        .collect();
    if chosen.is_empty() && ids.iter().any(|id| project.find_clip(*id).is_some()) {
        return Err(EditError::BadSpeed);
    }
    // ทำจากคลิปหลังมาหน้า การเลื่อนของคลิปหน้าจึงไม่ทำให้ตำแหน่งที่คำนวณไว้ผิด
    chosen.sort_by_key(|c| std::cmp::Reverse(c.start));
    let mut done = HashSet::new();
    let mut changed = false;
    for clip in chosen {
        if !done.insert(clip.link.unwrap_or(clip.id)) || clip.speed == speed {
            continue;
        }
        let duration = (i128::from(clip.duration) * i128::from(clip.speed) + i128::from(speed / 2))
            / i128::from(speed);
        let duration = Frame::try_from(duration).unwrap_or(Frame::MAX / 4).max(1);
        let group: Vec<ClipId> = project
            .tracks
            .iter()
            .flat_map(|t| &t.clips)
            .filter(|c| c.id == clip.id || (clip.link.is_some() && c.link == clip.link))
            .map(|c| c.id)
            .collect();
        for member in project.tracks.iter_mut().flat_map(|t| &mut t.clips) {
            if group.contains(&member.id) {
                member.speed = speed;
            }
        }
        // เรียกแม้ความยาวเท่าเดิม เพราะความเร็วใหม่อาจใช้เนื้อหาเกินท้ายไฟล์
        ripple_trim(project, clip.id, Edge::End, clip.start + duration)?;
        changed = true;
    }
    if changed {
        Ok(())
    } else {
        Err(EditError::NoChange)
    }
}
