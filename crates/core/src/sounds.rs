//! แทร็กเสียงหลายแทร็กของไฟล์เดียว และการแยกหรือรวมเสียงกับคลิปภาพ
//! คลิปเสียงหนึ่งคลิปเล่นหนึ่งแทร็กของไฟล์ (`Clip::sound`) ทุกแทร็กที่ลิงก์กันมีช่วงเวลาเท่ากัน

use crate::arrange::cut_out;
use crate::edit::{add_track, put_group, take_group};
use crate::effect::Effect;
use crate::timeline::{Clip, ClipId, Frame, Track, TrackKind, at_normal, full_volume};
use crate::transform::Transform;
use crate::transition::Transitions;
use crate::{EditError, Project, Ticks};
use std::collections::{BTreeMap, HashMap};
use uuid::Uuid;

/// ลิงก์ที่เหลือคลิปเดียวไม่มีความหมาย
pub(crate) fn settle_links(tracks: &mut [Track]) {
    let mut members: HashMap<Uuid, usize> = HashMap::new();
    for link in tracks.iter().flat_map(|t| &t.clips).filter_map(|c| c.link) {
        *members.entry(link).or_default() += 1;
    }
    for clip in tracks.iter_mut().flat_map(|t| &mut t.clips) {
        clip.link = clip.link.filter(|l| members[l] > 1);
    }
}

/// คลิปเสียงของแทร็กที่ `sound` ในช่วงเดียวกับ `clip`
fn sound_clip(clip: &Clip, sound: u32) -> Clip {
    Clip {
        id: Uuid::new_v4(),
        sound,
        text: None,
        transform: Transform::default(),
        effects: Vec::<Effect>::new(),
        transitions: Transitions::default(),
        volume: full_volume(),
        ..clip.clone()
    }
}

/// track เสียงที่ไม่ล็อกและว่างในช่วงนั้น ลำดับหลัง `after` ก่อน
fn free_track(tracks: &[Track], after: Option<usize>, start: Frame, end: Frame) -> Option<usize> {
    let open = |i: &usize| {
        let t = &tracks[*i];
        t.kind == TrackKind::Audio && !t.locked && t.is_free(start, end)
    };
    (after.map_or(0, |i| i + 1)..tracks.len()).find(open)
}

/// วางแทร็กเสียงที่เหลือของไฟล์ลง track เสียงถัดจาก `first` เท่าที่มี track ว่างรออยู่
pub(crate) fn place_rest(project: &mut Project, main: &Clip, first: usize) {
    let count = project
        .find_media(main.media_id)
        .map_or(0, |m| m.info.sound_count());
    let mut last = first;
    for sound in 1..count {
        let free = free_track(&project.tracks, Some(last), main.start, main.end());
        let Some(index) = free else { break };
        project.tracks[index].clips.push(sound_clip(main, sound));
        project.tracks[index].sort();
        last = index;
    }
}

/// ให้คลิปและคลิปที่ลิงก์กันมีเสียงตาม `wanted` พอดี แทร็กที่ยังไม่มีได้ track ว่าง หรือ track ใหม่
pub(crate) fn set_sounds(
    project: &mut Project,
    id: ClipId,
    wanted: &[u32],
) -> Result<(), EditError> {
    let base = project.find_clip(id).ok_or(EditError::UnknownClip(id))?;
    let base = base.clone();
    let count = project
        .find_media(base.media_id)
        .map_or(0, |m| m.info.sound_count());
    let mut wanted = wanted.to_vec();
    wanted.sort_unstable();
    wanted.dedup();
    if wanted.iter().any(|s| *s >= count) {
        return Err(EditError::NoSuchSound);
    }
    let mut group = take_group(project, id)?;
    let audio = |project: &Project, i: usize| project.tracks[i].kind == TrackKind::Audio;
    group.retain(|(i, c)| !audio(project, *i) || wanted.contains(&c.sound));
    if group.is_empty() && wanted.is_empty() {
        // คลิปที่ไม่มีทั้งภาพและเสียงคือการลบ ซึ่งมีคำสั่งของตัวเอง
        return Err(EditError::NoSuchSound);
    }
    let link = base.link.unwrap_or_else(Uuid::new_v4);
    group.iter_mut().for_each(|(_, c)| c.link = Some(link));
    let mut used: Vec<(u32, usize)> = group
        .iter()
        .filter(|(i, _)| audio(project, *i))
        .map(|(i, c)| (c.sound, *i))
        .collect();
    put_group(&mut project.tracks, group, base.start);
    for sound in wanted {
        if used.iter().any(|(s, _)| *s == sound) {
            continue;
        }
        let before = used.iter().filter(|(s, _)| *s < sound).max().map(|u| u.1);
        let tracks = &mut project.tracks;
        let free = free_track(tracks, before, base.start, base.end())
            .or_else(|| free_track(tracks, None, base.start, base.end()));
        // track เสียงใหม่อยู่ล่างสุด ลำดับของ track เดิมจึงไม่เปลี่ยน
        let index = free.unwrap_or_else(|| add_track(tracks, TrackKind::Audio));
        let mut clip = sound_clip(&base, sound);
        clip.link = Some(link);
        tracks[index].clips.push(clip);
        tracks[index].sort();
        used.push((sound, index));
    }
    settle_links(&mut project.tracks);
    Ok(())
}

/// แยกคลิปใน `ids` ออกจากคลิปที่ลิงก์กัน แต่ละคลิปจึงย้าย ตัด และลบได้เอง
pub(crate) fn unlink(project: &mut Project, ids: &[ClipId]) -> Result<(), EditError> {
    for track in &mut project.tracks {
        let locked = track.locked;
        for clip in &mut track.clips {
            if clip.link.is_some() && ids.contains(&clip.id) {
                if locked {
                    return Err(EditError::Locked(track.id));
                }
                clip.link = None;
            }
        }
    }
    settle_links(&mut project.tracks);
    Ok(())
}

/// ใช้เนื้อหาช่วงเดียวกันของไฟล์บางส่วน
fn shares_content(project: &Project, a: &Clip, b: &Clip) -> bool {
    let rate = project.settings.frame_rate;
    let end = |c: &Clip| c.source_in.0 + c.source_span(c.duration, rate).0;
    a.media_id == b.media_id && a.source_in.0 < end(b) && b.source_in.0 < end(a)
}

/// ระยะเป็นเฟรมที่ `sound` เหลื่อมจากภาพ 0 คือปากตรงกับเสียง ความเร็วต่างกันถือว่าเหลื่อมเสมอ
fn drift(project: &Project, picture: &Clip, sound: &Clip) -> Option<Frame> {
    if picture.speed != sound.speed {
        return None;
    }
    let rate = project.settings.frame_rate;
    let ahead = at_normal(
        Ticks(sound.source_in.0 - picture.source_in.0),
        picture.speed,
    );
    let half = rate.ticks(1).0 / 2;
    Some(sound.start - picture.start - rate.frames(Ticks(ahead.0 + half)))
}

fn on_tracks(project: &Project, kind: TrackKind) -> impl Iterator<Item = (usize, &Clip)> {
    let tracks = project.tracks.iter().enumerate();
    let tracks = tracks.filter(move |(_, t)| t.kind == kind);
    tracks.flat_map(|(i, t)| t.clips.iter().map(move |c| (i, c)))
}

/// รวมเสียงที่แยกไว้กลับไปลิงก์กับคลิปภาพของไฟล์เดียวกัน เสียงได้ช่วงเวลาเท่าภาพเพื่อให้ตรงกันอีกครั้ง
/// ถ้า `ids` มีแต่ภาพหรือมีแต่เสียง จะหาอีกฝั่งที่ใกล้ที่สุดให้
pub(crate) fn link(project: &mut Project, ids: &[ClipId]) -> Result<(), EditError> {
    let pictures = || on_tracks(project, TrackKind::Visual).map(|(_, c)| c);
    let pictures = || pictures().filter(|c| c.text.is_none());
    let listed = |c: &Clip| ids.contains(&c.id);
    let mut targets: Vec<ClipId> = pictures().filter(|c| listed(c)).map(|c| c.id).collect();
    if targets.is_empty() {
        let sounds = on_tracks(project, TrackKind::Audio).map(|(_, c)| c);
        for sound in sounds.filter(|c| listed(c) && c.link.is_none()) {
            let near = pictures()
                .filter(|p| shares_content(project, p, sound))
                .min_by_key(|p| (p.start - sound.start).abs());
            targets.extend(near.map(|p| p.id).filter(|id| !targets.contains(id)));
        }
    }
    let mut joined = false;
    for id in targets {
        joined |= link_picture(project, id, ids)?;
    }
    if joined {
        Ok(())
    } else {
        Err(EditError::NothingToLink)
    }
}

/// คืน false ถ้าไม่มีเสียงให้รวม
fn link_picture(project: &mut Project, id: ClipId, ids: &[ClipId]) -> Result<bool, EditError> {
    let picture = project.find_clip(id).ok_or(EditError::UnknownClip(id))?;
    let picture = picture.clone();
    let has: Vec<u32> = on_tracks(project, TrackKind::Audio)
        .filter(|(_, c)| c.link.is_some() && c.link == picture.link)
        .map(|(_, c)| c.sound)
        .collect();
    // เสียงที่เลือกไว้เองใช้ก่อน แม้ถูกตัดจนไม่มีเนื้อหาช่วงเดียวกับภาพ
    let order = |c: &Clip| (!ids.contains(&c.id), (c.start - picture.start).abs());
    let mut best: BTreeMap<u32, (usize, Clip)> = BTreeMap::new();
    for (index, clip) in on_tracks(project, TrackKind::Audio) {
        let usable = clip.link.is_none()
            && clip.media_id == picture.media_id
            && !has.contains(&clip.sound)
            && (ids.contains(&clip.id) || shares_content(project, &picture, clip));
        let better = |old: &(usize, Clip)| order(clip) < order(&old.1);
        if usable && best.get(&clip.sound).is_none_or(better) {
            best.insert(clip.sound, (index, clip.clone()));
        }
    }
    if best.is_empty() {
        return Ok(false);
    }
    let mut tracks = project.tracks.iter();
    let home = tracks.find(|t| t.clips.iter().any(|c| c.id == id));
    if let Some(home) = home.filter(|t| t.locked) {
        return Err(EditError::Locked(home.id));
    }
    join(project, &picture, best.into_values().collect())?;
    Ok(true)
}

fn join(
    project: &mut Project,
    picture: &Clip,
    sounds: Vec<(usize, Clip)>,
) -> Result<(), EditError> {
    let (start, end) = (picture.start, picture.end());
    let link = picture.link.unwrap_or_else(Uuid::new_v4);
    for (index, sound) in sounds {
        if project.tracks[index].locked {
            return Err(EditError::Locked(project.tracks[index].id));
        }
        // ชิ้นอื่นของเสียงเดียวกันที่ยังตรงกับภาพ เช่นเสียงที่ถูกตัดแบ่งหลังแยก รวมเป็นชิ้นเดียว
        // ส่วนที่เลยขอบภาพเหลือไว้ที่เดิม เช่นเมื่อภาพถูกตัดแบ่งหลังแยก
        let same = |c: &Clip| {
            c.id != sound.id
                && c.link.is_none()
                && (c.media_id, c.sound) == (picture.media_id, sound.sound)
        };
        let pieces: Vec<Clip> = project.tracks[index]
            .clips
            .iter()
            .filter(|c| c.id == sound.id || (same(c) && c.overlaps(start, end)))
            .filter(|c| c.id == sound.id || drift(project, picture, c) == Some(0))
            .cloned()
            .collect();
        let mut left_over = Vec::new();
        for piece in &pieces {
            if drift(project, picture, piece) == Some(0) {
                let rest = cut_out(project, piece, start, end).into_iter().flatten();
                left_over.extend(rest.map(|c| Clip {
                    id: Uuid::new_v4(),
                    ..c
                }));
            }
        }
        let mut joined = sound.clone();
        if let Some(late) = drift(project, picture, &sound) {
            // Keyframe ระดับเสียงติดอยู่กับเนื้อหา
            joined.shift_keyframes(start - (sound.start - late));
        }
        // ต้นคลิปอาจอยู่ที่เดิมแต่เริ่มที่เนื้อหาอื่น
        if sound.start != start || sound.source_in != picture.source_in {
            joined.transitions.start = None;
        }
        if sound.end() != end {
            joined.transitions.end = None;
        }
        joined.start = start;
        joined.duration = picture.duration;
        joined.source_in = picture.source_in;
        joined.speed = picture.speed;
        joined.link = Some(link);
        let track = &mut project.tracks[index];
        track.clips.retain(|c| !pieces.iter().any(|p| p.id == c.id));
        if !track.is_free(start, end) {
            return Err(EditError::SoundBlocked);
        }
        track.clips.push(joined);
        track.clips.extend(left_over);
        track.sort();
    }
    let clips = project.tracks.iter_mut().flat_map(|t| &mut t.clips);
    for clip in clips.filter(|c| c.id == picture.id) {
        clip.link = Some(link);
    }
    Ok(())
}
