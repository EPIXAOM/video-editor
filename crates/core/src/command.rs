use crate::audio::FilterId;
use crate::edit::{self, TimelineCommand};
use crate::effect::EffectId;
use crate::folder::{self, FolderId};
use crate::marker::MarkerId;
use crate::media::{MediaId, MediaRef, same_path};
use crate::project::SettingsError;
use crate::timeline::{ClipId, TrackId, available_frames};
use crate::{Project, Settings, retime};
use std::collections::HashSet;

/// ทางเดียวที่แก้ Project ได้
#[derive(Debug, Clone)]
pub enum Command {
    AddMedia(Vec<MediaRef>),
    RemoveMedia(Vec<MediaId>),
    /// นำไฟล์ และโฟลเดอร์พร้อมทุกอย่างข้างใน ออกด้วยกัน
    RemoveItems {
        media: Vec<MediaId>,
        folders: Vec<FolderId>,
    },
    /// จัดไฟล์ที่นำเข้าลงโฟลเดอร์ตามชื่อแต่ละชั้น
    FileMedia {
        into: Option<FolderId>,
        items: Vec<(Vec<String>, MediaId)>,
    },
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
    #[error("clip {0} is not a text clip")]
    NotText(ClipId),
    #[error("the file has no such audio track")]
    NoSuchSound,
    #[error("there is no detached sound of the same file to link")]
    NothingToLink,
    #[error("another clip is in the way of the sound")]
    SoundBlocked,
    #[error("marker {0} does not exist")]
    UnknownMarker(MarkerId),
    #[error("too many markers")]
    TooManyMarkers,
    #[error("too many subtitles")]
    TooManyCues,
    #[error("folder {0} does not exist")]
    UnknownFolder(FolderId),
    #[error("folder names must not be empty")]
    BadFolderName,
    #[error("a folder cannot go inside itself")]
    FolderInItself,
    #[error("too many folders")]
    TooManyFolders,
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
            Self::RemoveMedia(ids) => remove_media(next, &ids)?,
            Self::RemoveItems { media, folders } => folder::remove(next, media, &folders)?,
            Self::FileMedia { into, items } => folder::file(next, into, items)?,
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

pub(crate) fn remove_media(project: &mut Project, ids: &[MediaId]) -> Result<(), EditError> {
    let known: HashSet<MediaId> = project.media.iter().map(|m| m.id).collect();
    if let Some(&id) = ids.iter().find(|id| !known.contains(id)) {
        return Err(EditError::UnknownMedia(id));
    }
    let clips = project.tracks.iter().flat_map(|t| &t.clips);
    let used: HashSet<MediaId> = clips.map(|c| c.media_id).collect();
    if let Some(&id) = ids.iter().find(|id| used.contains(id)) {
        return Err(EditError::MediaInUse(id));
    }
    let gone: HashSet<MediaId> = ids.iter().copied().collect();
    project.media.retain(|m| !gone.contains(&m.id));
    for folder in &mut project.folders {
        folder.media.retain(|id| !gone.contains(id));
    }
    Ok(())
}

fn relink(project: &mut Project, item: MediaRef) -> Result<(), EditError> {
    let id = item.id;
    let rate = project.settings.frame_rate;
    let clips = project.tracks.iter().flat_map(|t| &t.clips);
    let long_enough = clips
        .filter(|c| c.media_id == id)
        .all(|c| c.duration <= available_frames(&item, c.source_in, c.speed, rate));
    let sounds = project.tracks.iter().flat_map(|t| &t.clips);
    let sounds = sounds.filter(|c| c.media_id == id).map(|c| c.sound).max();
    let enough_sounds = sounds.is_none_or(|s| s == 0 || s < item.info.sound_count());
    let media = project.media.iter_mut().find(|m| m.id == id);
    let media = media.ok_or(EditError::UnknownMedia(id))?;
    let (old, new) = (&media.info, &item.info);
    let same_kind = old.kind == new.kind
        && new.video.is_some() >= old.video.is_some()
        && new.audio.is_some() >= old.audio.is_some();
    if !same_kind || !long_enough || !enough_sounds {
        return Err(EditError::DoesNotFit(id));
    }
    *media = item;
    Ok(())
}
