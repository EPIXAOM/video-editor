//! เปลี่ยนค่าของ Project หลังตัดต่อไปแล้ว โดยให้เนื้อหาอยู่ ณ เวลาเดิม

use crate::timeline::{Clip, ClipId, Frame, Source, at_speed};
use crate::transform::ParamKind;
use crate::{EditError, Project, Settings, Ticks};
use std::collections::HashMap;
use uuid::Uuid;

pub(crate) fn change_settings(project: &mut Project, settings: Settings) -> Result<(), EditError> {
    settings.validate().map_err(EditError::BadSettings)?;
    let old = project.settings.frame_rate;
    let new = settings.frame_rate;
    let (old_rate, new_rate) = (old, new);
    let (width, height) = (settings.width, settings.height);
    let (was_width, was_height) = (project.settings.width, project.settings.height);
    if (width, height) != (was_width, was_height) {
        let across = f64::from(width) / f64::from(was_width);
        let down = f64::from(height) / f64::from(was_height);
        scale_texts(project, across, down);
    }
    project.settings = settings;
    if old == new {
        return Ok(());
    }

    // คลิปที่ลิงก์กันต้องได้ผลเดียวกัน จึงคำนวณครั้งเดียวต่อกลุ่มแล้วใช้ร่วมกัน
    let mut groups: Vec<(Clip, Vec<usize>)> = Vec::new();
    let mut known: HashMap<Uuid, usize> = HashMap::new();
    for (index, track) in project.tracks.iter().enumerate() {
        for clip in &track.clips {
            let key = clip.link.unwrap_or(clip.id);
            let group = *known.entry(key).or_insert_with(|| {
                groups.push((clip.clone(), Vec::new()));
                groups.len() - 1
            });
            groups[group].1.push(index);
        }
    }
    groups.sort_by_key(|(clip, _)| clip.start);

    let mut free_from: Vec<Frame> = vec![0; project.tracks.len()];
    // ตำแหน่งเดิมของแต่ละกลุ่ม สำหรับแปลง Keyframe ซึ่งนับจากต้นคลิป
    let mut old_start: HashMap<Uuid, Frame> = HashMap::new();
    let mut changed: HashMap<Uuid, Clip> = HashMap::new();
    for (mut clip, tracks) in groups {
        let groups_start = clip.start;
        let earliest = tracks.iter().map(|t| free_from[*t]).max().unwrap_or(0);
        // คลิปที่สั้นกว่าหนึ่งเฟรมของอัตราใหม่ยังต้องเหลืออย่างน้อยหนึ่งเฟรม
        let start = new.nearest(old, clip.start).max(earliest);
        let end = new.nearest(old, clip.end()).max(start + 1);
        let source_of_clip = project.source_of(&clip)?;
        let mut duration = end - start;
        if let Source::Media(media) = source_of_clip
            && !source_of_clip.is_still()
        {
            // ขอบคลิปขยับไม่เกินครึ่งเฟรม เลื่อนจุดเริ่มในไฟล์ตามเพื่อให้ภาพและเสียงอยู่ที่เวลาเดิม
            let moved = at_speed(
                Ticks(new.ticks(start).0 - old.ticks(clip.start).0),
                clip.speed,
            )
            .0;
            let last = media.info.duration.map_or(0, |d| d.0 - new.ticks(1).0);
            let source = (clip.source_in.0 + moved).min(last).max(0);
            clip.source_in = Ticks(source);
            duration = duration.min(source_of_clip.available(clip.source_in, clip.speed, new));
        }
        if duration < 1 {
            return Err(EditError::DoesNotFit(clip.media_id));
        }
        (clip.start, clip.duration) = (start, duration);
        tracks.iter().for_each(|t| free_from[*t] = clip.end());
        old_start.insert(clip.link.unwrap_or(clip.id), groups_start);
        changed.insert(clip.link.unwrap_or(clip.id), clip);
    }
    for clip in project.tracks.iter_mut().flat_map(|t| &mut t.clips) {
        let id: ClipId = clip.id;
        let key = clip.link.unwrap_or(id);
        if let (Some(new), Some(&was)) = (changed.get(&key), old_start.get(&key)) {
            // ค่าภาพเป็นของแต่ละคลิป ไม่ใช้ร่วมกับคลิปเสียงที่ลิงก์อยู่
            let mut own = clip.clone();
            own.retime_keyframes(|f| new_rate.nearest(old_rate, was + f) - new.start);
            let transitions = own.transitions.retimed(|d| new_rate.nearest(old_rate, d));
            *clip = Clip {
                id,
                sound: own.sound,
                transform: own.transform,
                effects: own.effects,
                transitions,
                volume: own.volume,
                text: own.text,
                ..new.clone()
            };
        }
    }
    for marker in &mut project.markers {
        let end = new_rate.nearest(old_rate, marker.start + marker.length);
        let point = marker.length == 0;
        marker.start = new_rate.nearest(old_rate, marker.start);
        // ช่วงยังเป็นช่วงแม้สั้นกว่าหนึ่งเฟรมของอัตราใหม่
        marker.length = if point {
            0
        } else {
            (end - marker.start).max(1)
        };
    }
    Ok(())
}

/// ภาพและวิดีโอถูกย่อขยายให้พอดีกรอบเอง ข้อความเก็บขนาดเป็นพิกเซลจึงต้องย่อขยายตาม
fn scale_texts(project: &mut Project, across: f64, down: f64) {
    for clip in project.tracks.iter_mut().flat_map(|t| &mut t.clips) {
        let Some(text) = &mut clip.text else { continue };
        **text = text.scaled(across.min(down));
        for (kind, by) in [(ParamKind::X, across), (ParamKind::Y, down)] {
            clip.transform.param_mut(kind).scale(by, &kind.range());
        }
    }
}
