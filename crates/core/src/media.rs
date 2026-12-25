use crate::Ticks;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use ts_rs::TS;
use uuid::Uuid;

pub type MediaId = Uuid;

/// อัตราเฟรมเก็บเป็นเศษส่วน เพราะ 29.97 คือ 30000/1001 ไม่ใช่ทศนิยม
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FrameRate {
    pub num: u32,
    pub den: u32,
}

impl FrameRate {
    /// ความยาวของ `frames` เฟรม
    pub fn ticks(self, frames: i64) -> Ticks {
        let scaled = i128::from(frames) * i128::from(Ticks::PER_SECOND) * i128::from(self.den);
        Ticks((scaled.div_euclid(i128::from(self.num))) as i64)
    }

    /// จำนวนเฟรมเต็มใน `ticks`
    pub fn frames(self, ticks: Ticks) -> i64 {
        let scaled = i128::from(ticks.0) * i128::from(self.num);
        let per_frame = i128::from(Ticks::PER_SECOND) * i128::from(self.den);
        scaled.div_euclid(per_frame) as i64
    }

    /// เฟรมของอัตรา `self` ที่ใกล้เวลาของ `frame` ในอัตรา `old` ที่สุด
    pub fn nearest(self, old: Self, frame: i64) -> i64 {
        self.frames(Ticks(old.ticks(frame).0 + self.ticks(1).0 / 2))
    }

    /// ตำแหน่ง sample เสียงของเฟรม คำนวณจากต้นเสมอเพื่อไม่ให้เศษสะสม
    pub fn samples(self, frame: i64, sample_rate: u32) -> i64 {
        let scaled = i128::from(frame) * i128::from(sample_rate) * i128::from(self.den);
        scaled.div_euclid(i128::from(self.num)) as i64
    }

    /// รับรูปแบบ `30000/1001` ของ FFprobe คืน None ถ้าไม่ทราบอัตรา (`0/0`)
    pub fn parse(text: &str) -> Option<Self> {
        let (num, den) = text.split_once('/')?;
        let (num, den) = (num.parse().ok()?, den.parse().ok()?);
        (num > 0 && den > 0).then_some(Self { num, den })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum MediaKind {
    Video,
    Audio,
    Image,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct VideoInfo {
    pub codec: String,
    /// ขนาดตามที่ผู้ชมเห็น คือหลังหมุนตามข้อมูลในไฟล์แล้ว
    pub width: u32,
    pub height: u32,
    pub frame_rate: Option<FrameRate>,
    pub pixel_format: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct AudioInfo {
    pub codec: String,
    pub sample_rate: u32,
    pub channels: u32,
    /// ชื่อแทร็กที่โปรแกรมอัดตั้งไว้ เช่นไมค์หรือเสียงเกม
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub kind: MediaKind,
    pub container: String,
    /// ภาพนิ่งไม่มีความยาว
    pub duration: Option<Ticks>,
    pub video: Option<VideoInfo>,
    /// แทร็กเสียงแรกของไฟล์
    pub audio: Option<AudioInfo>,
    /// แทร็กเสียงที่เหลือตามลำดับในไฟล์ None คือข้อมูลจากเวอร์ชันที่ยังไม่อ่านส่วนนี้
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub more_audio: Option<Vec<AudioInfo>>,
}

impl MediaInfo {
    /// แทร็กเสียงทุกแทร็กตามลำดับในไฟล์
    pub fn sounds(&self) -> impl Iterator<Item = &AudioInfo> {
        self.audio.iter().chain(self.more_audio.iter().flatten())
    }

    pub fn sound_count(&self) -> u32 {
        u32::try_from(self.sounds().count()).unwrap_or(u32::MAX)
    }

    /// มีเสียงแต่ยังไม่รู้ว่ามีกี่แทร็ก
    pub fn sounds_unknown(&self) -> bool {
        self.audio.is_some() && self.more_audio.is_none()
    }
}

/// การอ้างอิงไฟล์ต้นฉบับ โปรแกรมไม่คัดลอกและไม่แก้ไขไฟล์
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct MediaRef {
    #[ts(type = "string")]
    pub id: MediaId,
    #[ts(type = "string")]
    pub path: PathBuf,
    #[ts(type = "number")]
    pub size_bytes: u64,
    /// ใช้จำไฟล์ได้แม้ถูกย้ายหรือเปลี่ยนชื่อ
    pub fingerprint: String,
    pub info: MediaInfo,
}

/// Windows ไม่แยกตัวพิมพ์เล็กใหญ่ในชื่อไฟล์
pub fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ntsc_rate_stays_exact() {
        let rate = FrameRate::parse("30000/1001").unwrap();
        assert_eq!((rate.num, rate.den), (30000, 1001));
        assert_eq!(FrameRate::parse("0/0"), None);
    }
}
