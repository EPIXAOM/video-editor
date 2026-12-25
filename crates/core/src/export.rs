//! ค่าการส่งออก และ Preset ที่มาพร้อมโปรแกรม
//! กฎว่าค่าใดใช้ร่วมกันได้อยู่ใน `ve-export` เพราะขึ้นกับเครื่อง

use crate::media::FrameRate;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Container {
    Mp4,
    Mov,
    Mkv,
    /// ตั้งแต่ตัวนี้ลงไปมีเฉพาะเสียง
    Mp3,
    M4a,
    Wav,
    Flac,
}

impl Container {
    pub const VIDEO: [Self; 3] = [Self::Mp4, Self::Mov, Self::Mkv];
    pub const SOUND: [Self; 4] = [Self::Mp3, Self::M4a, Self::Wav, Self::Flac];

    pub fn all() -> impl Iterator<Item = Self> {
        Self::VIDEO.into_iter().chain(Self::SOUND)
    }

    /// Codec เดียวที่ใช้ในไฟล์เสียงชนิดนี้ None คือไฟล์วิดีโอ
    pub fn sound_codec(self) -> Option<AudioCodec> {
        match self {
            Self::Mp4 | Self::Mov | Self::Mkv => None,
            Self::Mp3 => Some(AudioCodec::Mp3),
            Self::M4a => Some(AudioCodec::Aac),
            Self::Wav => Some(AudioCodec::Pcm),
            Self::Flac => Some(AudioCodec::Flac),
        }
    }

    pub fn is_sound(self) -> bool {
        self.sound_codec().is_some()
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            Self::Mov => "mov",
            Self::Mkv => "mkv",
            Self::Mp3 => "mp3",
            Self::M4a => "m4a",
            Self::Wav => "wav",
            Self::Flac => "flac",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum Codec {
    #[serde(rename = "H.264")]
    H264,
    #[serde(rename = "H.265")]
    H265,
    #[serde(rename = "AV1")]
    Av1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum EncoderBackend {
    Nvenc,
    Amf,
    QuickSync,
    Software,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Quality {
    High,
    Medium,
    Small,
    /// ใช้ `video_kbps`
    Custom,
}

/// ยอมใช้เวลานานขึ้นเพื่อภาพที่ดีขึ้นใน Bitrate เท่าเดิม
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Effort {
    Fast,
    Balanced,
    Best,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export, rename = "CodecProfile")]
#[serde(rename_all = "camelCase")]
pub enum Profile {
    Auto,
    Main,
    High,
    Main10,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum AudioCodec {
    Aac,
    Opus,
    Flac,
    Pcm,
    /// ใช้กับไฟล์ MP3 เท่านั้น
    Mp3,
}

impl AudioCodec {
    /// เก็บเสียงครบทุก sample จึงไม่มี Bitrate ให้ตั้ง
    pub fn lossless(self) -> bool {
        matches!(self, Self::Flac | Self::Pcm)
    }
}

/// None ในทุกช่องแปลว่าตามโปรเจกต์ หรือให้โปรแกรมเลือก
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct ExportOptions {
    pub container: Container,
    pub codec: Codec,
    /// ความยาวด้านสั้น สัดส่วนภาพตามโปรเจกต์เสมอ
    pub short_side: Option<u32>,
    pub frame_rate: Option<FrameRate>,
    pub backend: Option<EncoderBackend>,
    pub quality: Quality,
    pub video_kbps: u32,
    pub effort: Effort,
    pub ten_bit: bool,
    pub profile: Profile,
    pub keyframe_ms: u32,
    pub audio_codec: AudioCodec,
    pub audio_kbps: u32,
    pub sample_rate: Option<u32>,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            container: Container::Mp4,
            codec: Codec::H264,
            short_side: None,
            frame_rate: None,
            backend: None,
            quality: Quality::High,
            video_kbps: 10_000,
            effort: Effort::Balanced,
            ten_bit: false,
            profile: Profile::Auto,
            keyframe_ms: 2000,
            audio_codec: AudioCodec::Aac,
            audio_kbps: 192,
            sample_rate: None,
        }
    }
}

pub const VIDEO_KBPS: std::ops::RangeInclusive<u32> = 200..=400_000;
pub const SAMPLE_RATES: [u32; 3] = [44_100, 48_000, 96_000];

impl ExportOptions {
    /// ตรวจค่าที่มาจากไฟล์หรือหน้าจอ
    pub fn check(&self) -> bool {
        let rate_ok = |r: FrameRate| {
            r.den > 0 && (1.0..=240.0).contains(&(f64::from(r.num) / f64::from(r.den)))
        };
        self.short_side
            .is_none_or(|s| (64..=8192).contains(&s) && s % 2 == 0)
            && self.frame_rate.is_none_or(rate_ok)
            && VIDEO_KBPS.contains(&self.video_kbps)
            && (100..=20_000).contains(&self.keyframe_ms)
            && (32..=510).contains(&self.audio_kbps)
            && self.sample_rate.is_none_or(|r| SAMPLE_RATES.contains(&r))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ExportPreset {
    /// None คือ Preset ที่มาพร้อมโปรแกรม
    #[ts(type = "string | null")]
    pub id: Option<uuid::Uuid>,
    pub name: String,
    pub options: ExportOptions,
}

pub const CUSTOM: &str = "กำหนดเอง";

pub fn builtin_presets() -> Vec<ExportPreset> {
    let youtube = |short_side| ExportOptions {
        short_side: Some(short_side),
        audio_kbps: 384,
        sample_rate: Some(48_000),
        ..ExportOptions::default()
    };
    let presets = [
        ("YouTube 1080p", youtube(1080)),
        ("YouTube 1440p", youtube(1440)),
        ("YouTube 4K", youtube(2160)),
        (
            "H.265 คุณภาพสูง",
            ExportOptions {
                codec: Codec::H265,
                effort: Effort::Best,
                audio_kbps: 320,
                ..ExportOptions::default()
            },
        ),
        (
            "H.265 ไฟล์เล็ก",
            ExportOptions {
                codec: Codec::H265,
                quality: Quality::Small,
                audio_kbps: 128,
                ..ExportOptions::default()
            },
        ),
        (
            "H.264 เปิดได้ทุกเครื่อง",
            ExportOptions {
                quality: Quality::Medium,
                profile: Profile::Main,
                sample_rate: Some(48_000),
                ..ExportOptions::default()
            },
        ),
        (
            "เฉพาะเสียง MP3",
            ExportOptions {
                container: Container::Mp3,
                audio_codec: AudioCodec::Mp3,
                audio_kbps: 320,
                sample_rate: Some(48_000),
                ..ExportOptions::default()
            },
        ),
        (
            "เฉพาะเสียง WAV ไม่บีบอัด",
            ExportOptions {
                container: Container::Wav,
                audio_codec: AudioCodec::Pcm,
                ..ExportOptions::default()
            },
        ),
        (CUSTOM, ExportOptions::default()),
    ];
    presets
        .into_iter()
        .map(|(name, options)| ExportPreset {
            id: None,
            name: name.into(),
            options,
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn builtin_presets_are_valid_and_survive_a_file() {
        let presets = builtin_presets();
        assert_eq!(presets.len(), 9);
        for p in presets {
            assert!(p.options.check(), "{}", p.name);
            let text = serde_json::to_string(&p.options).unwrap();
            let back: ExportOptions = serde_json::from_str(&text).unwrap();
            assert_eq!(back, p.options);
        }
        let partial: ExportOptions = serde_json::from_str(r#"{"codec":"AV1"}"#).unwrap();
        assert_eq!((partial.codec, partial.keyframe_ms), (Codec::Av1, 2000));
    }

    #[test]
    fn values_out_of_range_are_refused() {
        let bad: [fn(&mut ExportOptions); 7] = [
            |o| o.short_side = Some(63),
            |o| o.short_side = Some(721),
            |o| o.frame_rate = Some(FrameRate { num: 30, den: 0 }),
            |o| o.video_kbps = 0,
            |o| o.keyframe_ms = 0,
            |o| o.audio_kbps = 9999,
            |o| o.sample_rate = Some(1),
        ];
        for change in bad {
            let mut options = ExportOptions::default();
            change(&mut options);
            assert!(!options.check(), "{options:?}");
        }
    }
}
