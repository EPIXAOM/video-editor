use crate::audio::Master;
use crate::folder::Folder;
use crate::marker::Marker;
use crate::media::{FrameRate, MediaId, MediaRef};
use crate::timeline::{Track, default_tracks};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub width: u32,
    pub height: u32,
    pub frame_rate: FrameRate,
    pub sample_rate: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SettingsError {
    #[error("width and height must be even and between 16 and 8192")]
    Size,
    #[error("frame rate must be between 1 and 120")]
    FrameRate,
    #[error("sample rate must be 44100 or 48000")]
    SampleRate,
}

impl Settings {
    pub fn validate(&self) -> Result<(), SettingsError> {
        let size_ok = |n: u32| (16..=8192).contains(&n) && n.is_multiple_of(2);
        if !size_ok(self.width) || !size_ok(self.height) {
            return Err(SettingsError::Size);
        }
        let FrameRate { num, den } = self.frame_rate;
        if den == 0 || num < den || u64::from(num) > u64::from(den) * 120 {
            return Err(SettingsError::FrameRate);
        }
        if ![44_100, 48_000].contains(&self.sample_rate) {
            return Err(SettingsError::SampleRate);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    #[ts(type = "string")]
    pub id: Uuid,
    pub name: String,
    pub settings: Settings,
    pub media: Vec<MediaRef>,
    pub tracks: Vec<Track>,
    /// ไฟล์ก่อน M9 ไม่มี ได้ค่าที่ไม่เปลี่ยนเสียง
    #[serde(default)]
    pub master: Master,
    /// เรียงตามเวลา
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<Marker>>")]
    pub markers: Vec<Marker>,
    /// โฟลเดอร์ที่จัดไฟล์ในโปรเจกต์
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(optional, as = "Option<Vec<Folder>>")]
    pub folders: Vec<Folder>,
}

impl Project {
    pub fn new(name: String, settings: Settings) -> Result<Self, SettingsError> {
        settings.validate()?;
        Ok(Self {
            id: Uuid::new_v4(),
            name,
            settings,
            media: Vec::new(),
            tracks: default_tracks(),
            master: Master::default(),
            markers: Vec::new(),
            folders: Vec::new(),
        })
    }

    pub fn find_media(&self, id: MediaId) -> Option<&MediaRef> {
        self.media.iter().find(|m| m.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_limits() {
        let ok = Settings {
            width: 1920,
            height: 1080,
            frame_rate: FrameRate {
                num: 30000,
                den: 1001,
            },
            sample_rate: 48_000,
        };
        assert_eq!(ok.validate(), Ok(()));
        let check = |change: fn(&mut Settings)| {
            let mut s = ok.clone();
            change(&mut s);
            s.validate()
        };
        assert_eq!(check(|s| s.width = 1921), Err(SettingsError::Size));
        assert_eq!(check(|s| s.height = 0), Err(SettingsError::Size));
        assert_eq!(
            check(|s| s.frame_rate.den = 0),
            Err(SettingsError::FrameRate)
        );
        assert_eq!(
            check(|s| s.frame_rate.num = 500_000),
            Err(SettingsError::FrameRate)
        );
        assert_eq!(
            check(|s| s.sample_rate = 8000),
            Err(SettingsError::SampleRate)
        );
    }
}
