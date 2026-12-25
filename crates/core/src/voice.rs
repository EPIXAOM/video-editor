//! วางเสียงพากย์ที่อัดเสร็จลง Timeline

use crate::audio::Filter;
use crate::media::MediaId;
use crate::timeline::{
    Clip, Frame, NORMAL_SPEED, TrackId, TrackKind, available_frames, full_volume,
};
use crate::transform::Transform;
use crate::transition::Transitions;
use crate::{EditError, Project, Ticks, audio, edit};
use uuid::Uuid;

const TRACK_NAME: &str = "เสียงพากย์";

/// `track` คือ track ที่เลือกไว้ ถ้าไม่ระบุได้ track ใหม่พร้อม `filters`
/// ถ้าช่วงนั้นมีคลิปอยู่แล้ว ได้ track ใหม่ที่มี Filter ชุดเดียวกัน เสียงที่อัดไว้ก่อนจึงไม่หาย
pub(crate) fn add(
    project: &mut Project,
    media_id: MediaId,
    track: Option<TrackId>,
    filters: &[Filter],
    at: Frame,
    source_in: Ticks,
) -> Result<(), EditError> {
    let media = project.find_media(media_id);
    let media = media.ok_or(EditError::UnknownMedia(media_id))?;
    let start = at.max(0);
    let source_in = Ticks(source_in.0.max(0));
    let rate = project.settings.frame_rate;
    let duration = available_frames(media, source_in, NORMAL_SPEED, rate);
    if media.info.audio.is_none() || duration < 1 {
        return Err(EditError::DoesNotFit(media_id));
    }
    let chosen = match track {
        Some(id) => {
            let found = project.find_track(id).ok_or(EditError::UnknownTrack(id))?;
            if found.kind != TrackKind::Audio {
                return Err(EditError::WrongTrack);
            }
            Some(found)
        }
        None => None,
    };
    let free = chosen.filter(|t| !t.locked && t.is_free(start, start + duration));
    let index = match free.map(|t| t.id) {
        Some(id) => project.tracks.iter().position(|t| t.id == id),
        None => {
            let filters = chosen.map_or(filters, |t| &t.filters);
            let filters: Vec<Filter> = filters.iter().map(Filter::renewed).collect();
            if !audio::filters_ok(&filters) {
                return Err(EditError::TooManyFilters);
            }
            let index = edit::add_named_track(&mut project.tracks, TrackKind::Audio, TRACK_NAME);
            project.tracks[index].filters = filters;
            Some(index)
        }
    };
    let track = &mut project.tracks[index.ok_or(EditError::NoChange)?];
    track.clips.push(Clip {
        id: Uuid::new_v4(),
        media_id,
        sound: 0,
        text: None,
        start,
        duration,
        source_in,
        speed: NORMAL_SPEED,
        link: None,
        transform: Transform::default(),
        effects: Vec::new(),
        transitions: Transitions::default(),
        volume: full_volume(),
    });
    track.sort();
    Ok(())
}
