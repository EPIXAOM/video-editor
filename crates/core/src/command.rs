use crate::audio::FilterId;
use crate::edit::{self, TimelineCommand};
use crate::effect::EffectId;
use crate::media::{MediaId, MediaRef, same_path};
use crate::project::SettingsError;
use crate::timeline::{ClipId, TrackId, available_frames};
use crate::{Project, Settings, retime};

/// ทางเดียวที่แก้ Project ได้
#[derive(Debug, Clone)]
pub enum Command {
    AddMedia(Vec<MediaRef>),
    RemoveMedia(Vec<MediaId>),
    /// เปลี่ยนไฟล์ของรายการที่มี id เดียวกัน เช่นเมื่อไฟล์ถูกย้าย
    Relink(Vec<MediaRef>),
    /// ถ้าอัตราเฟรมเปลี่ยน คลิปทุกตัวจะอยู่ ณ เวลาเดิมให้ใกล้ที่สุด
    ChangeSettings(Settings),
    /// กลับไปใช้เวอร์ชันก่อนหน้าทั้งชุด
    Restore(Box<Project>),
    Timeline(TimelineCommand),
    /// ทำหลายคำสั่งเป็นขั้นเดียว จึงเลิกทำพร้อมกัน
    Batch(Vec<Command>),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EditError {
    #[error("media {0} is not in the project")]
    UnknownMedia(MediaId),
    #[error("clip {0} is not on the timeline")]
    UnknownClip(ClipId),
    #[error("media {0} is used on the timeline")]
    MediaInUse(MediaId),
    #[error("the length of media {0} is unknown")]
    UnknownLength(MediaId),
    #[error("media {0} is too short or of the wrong kind for its clips")]
    DoesNotFit(MediaId),
    #[error(transparent)]
    BadSettings(#[from] SettingsError),
    #[error("track {0} does not exist")]
    UnknownTrack(TrackId),
    #[error("track {0} is locked")]
    Locked(TrackId),
    #[error("the last track of its kind cannot be removed")]
    LastTrack,
    #[error("the clip cannot go on that kind of track")]
    WrongTrack,
    #[error("track names must have 1 to 40 characters")]
    BadName,
    #[error("another clip is in the way")]
    Occupied,
    #[error("speed must be 10% to 1000% and pictures cannot change speed")]
    BadSpeed,
    #[error("effect {0} is not on the clip")]
    UnknownEffect(EffectId),
    #[error("there is no transition on that edge of clip {0}")]
    UnknownTransition(ClipId),
    #[error("filter {0} is not on the track")]
    UnknownFilter(FilterId),
    #[error("there are too many filters")]
    TooManyFilters,
    #[error("the effect has no value named {0}")]
    UnknownParam(String),
    #[error("the command changes nothing")]
    NoChange,
}

impl Command {
    /// คืน Project ชุดใหม่ ถ้าผิดพลาดของเดิมไม่เปลี่ยน
    pub fn apply(self, project: &Project) -> Result<Project, EditError> {
        let mut next = project.clone();
        self.run(&mut next)?;
        debug_assert_eq!(next.check_timeline(), Ok(()));
        if next == *project {
            return Err(EditError::NoChange);
        }
        Ok(next)
    }

    fn run(self, next: &mut Project) -> Result<(), EditError> {
        match self {
            Self::AddMedia(items) => {
                for item in items {
                    if !next.media.iter().any(|m| same_path(&m.path, &item.path)) {
                        next.media.push(item);
                    }
                }
            }
            Self::RemoveMedia(ids) => {
                if let Some(&id) = ids.iter().find(|&&id| next.find_media(id).is_none()) {
                    return Err(EditError::UnknownMedia(id));
                }
                let used = |id: &&MediaId| {
                    let mut clips = next.tracks.iter().flat_map(|t| &t.clips);
                    clips.any(|c| c.media_id == **id)
                };
                if let Some(&id) = ids.iter().find(used) {
                    return Err(EditError::MediaInUse(id));
                }
                next.media.retain(|m| !ids.contains(&m.id));
            }
            Self::Relink(items) => {
                for item in items {
                    relink(next, item)?;
                }
            }
            Self::ChangeSettings(settings) => retime::change_settings(next, settings)?,
            Self::Restore(old) => *next = *old,
            Self::Timeline(command) => edit::apply(command, next)?,
            Self::Batch(commands) => {
                for command in commands {
                    command.run(next)?;
                }
            }
        }
        Ok(())
    }
}

fn relink(project: &mut Project, item: MediaRef) -> Result<(), EditError> {
    let id = item.id;
    let rate = project.settings.frame_rate;
    let clips = project.tracks.iter().flat_map(|t| &t.clips);
    let long_enough = clips
        .filter(|c| c.media_id == id)
        .all(|c| c.duration <= available_frames(&item, c.source_in, c.speed, rate));
    let media = project.media.iter_mut().find(|m| m.id == id);
    let media = media.ok_or(EditError::UnknownMedia(id))?;
    let (old, new) = (&media.info, &item.info);
    let same_kind = old.kind == new.kind
        && new.video.is_some() >= old.video.is_some()
        && new.audio.is_some() >= old.audio.is_some();
    if !same_kind || !long_enough {
        return Err(EditError::DoesNotFit(id));
    }
    *media = item;
    Ok(())
}
