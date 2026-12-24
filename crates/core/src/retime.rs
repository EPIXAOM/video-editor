//! เปลี่ยนค่าของ Project หลังตัดต่อไปแล้ว โดยให้เนื้อหาอยู่ ณ เวลาเดิม

use crate::media::MediaKind;
use crate::timeline::{Clip, ClipId, Frame, at_speed, available_frames};
use crate::{EditError, Project, Settings, Ticks};
use std::collections::HashMap;
use uuid::Uuid;

pub(crate) fn change_settings(project: &mut Project, settings: Settings) -> Result<(), EditError> {
    settings.validate().map_err(EditError::BadSettings)?;
    let old = project.settings.frame_rate;
    let new = settings.frame_rate;
    let (old_rate, new_rate) = (old, new);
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
        let media = project
            .find_media(clip.media_id)
            .ok_or(EditError::UnknownMedia(clip.media_id))?;
        let mut duration = end - start;
        if media.info.kind != MediaKind::Image {
            // ขอบคลิปขยับไม่เกินครึ่งเฟรม เลื่อนจุดเริ่มในไฟล์ตามเพื่อให้ภาพและเสียงอยู่ที่เวลาเดิม
            let moved = at_speed(
                Ticks(new.ticks(start).0 - old.ticks(clip.start).0),
                clip.speed,
            )
            .0;
            let last = media.info.duration.map_or(0, |d| d.0 - new.ticks(1).0);
            let source = (clip.source_in.0 + moved).min(last).max(0);
            clip.source_in = Ticks(source);
            duration = duration.min(available_frames(media, clip.source_in, clip.speed, new));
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
                transform: own.transform,
                effects: own.effects,
                transitions,
                volume: own.volume,
                ..new.clone()
            };
        }
    }
    Ok(())
}
