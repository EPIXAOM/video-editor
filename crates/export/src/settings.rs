//! ค่าที่ตกลงแล้ว → คำสั่งของ FFmpeg

use crate::ExportError;
use crate::plan::plan;
use serde::Deserialize;
use std::ops::Range;
use std::path::PathBuf;
use ts_rs::TS;
use ve_core::Settings;
use ve_core::export::{
    AudioCodec, Codec, Container, Effort, EncoderBackend, ExportOptions, Profile, Quality,
};
use ve_core::media::FrameRate;
use ve_core::timeline::Frame;
use ve_media::decode::FrameSize;
use ve_media::encoders::{self, EncoderStatus};

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ExportSettings {
    #[ts(type = "string")]
    pub output: PathBuf,
    /// ชื่อ encoder ของ FFmpeg จาก `ExportPlan` ว่างเมื่อส่งออกเฉพาะเสียง
    pub encoder: String,
    /// ไม่ระบุคือทั้ง Timeline
    #[serde(default)]
    #[ts(optional)]
    pub range: Option<ExportRange>,
    pub options: ExportOptions,
}

/// เฟรมของ Timeline ตั้งแต่ `start` จนก่อนถึง `end`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[ts(export)]
pub struct ExportRange {
    #[ts(type = "number")]
    pub start: Frame,
    #[ts(type = "number")]
    pub end: Frame,
}

impl ExportRange {
    /// ส่วนที่อยู่ใน Timeline ซึ่งยาว `end` เฟรม
    pub fn within(range: Option<Self>, end: Frame) -> Result<Range<Frame>, ExportError> {
        if end == 0 {
            return Err(ExportError::EmptyTimeline);
        }
        let Some(range) = range else {
            return Ok(0..end);
        };
        let (start, end) = (range.start.max(0), range.end.min(end));
        if start < end {
            Ok(start..end)
        } else {
            Err(ExportError::EmptyRange)
        }
    }
}

/// บิตต่อวินาทีของภาพ คิดจากจำนวนพิกเซล จึงประเมินขนาดไฟล์ล่วงหน้าได้
pub(crate) fn video_bitrate(
    options: &ExportOptions,
    (width, height): (u32, u32),
    rate: FrameRate,
) -> u64 {
    let per_pixel = match options.quality {
        Quality::High => 0.16,
        Quality::Medium => 0.09,
        Quality::Small => 0.045,
        Quality::Custom => return u64::from(options.video_kbps) * 1000,
    };
    let codec = match options.codec {
        Codec::H264 => 1.0,
        Codec::H265 => 0.65,
        Codec::Av1 => 0.55,
    };
    let fps = f64::from(rate.num) / f64::from(rate.den);
    let pixels = f64::from(width) * f64::from(height) * fps;
    ((pixels * per_pixel * codec) as u64).max(200_000)
}

pub(crate) fn audio_bitrate(options: &ExportOptions, sample_rate: u32) -> u64 {
    let raw = u64::from(sample_rate) * 24 * 2;
    match options.audio_codec {
        AudioCodec::Aac | AudioCodec::Opus | AudioCodec::Mp3 => {
            u64::from(options.audio_kbps) * 1000
        }
        AudioCodec::Flac => raw * 3 / 4,
        AudioCodec::Pcm => raw,
    }
}

/// ค่าทั้งหมดที่ตัวส่งออกใช้ ผ่านกฎใน `plan` แล้ว
#[derive(Debug, Clone)]
pub(crate) struct Resolved {
    pub options: ExportOptions,
    pub encoder: String,
    pub backend: EncoderBackend,
    pub size: FrameSize,
    pub rate: FrameRate,
    pub frames: i64,
    pub sample_rate: u32,
    pub bitrate: u64,
    pub bytes: u64,
}

impl ExportSettings {
    /// ตรวจซ้ำที่นี่ เพราะค่าอาจมาจากที่อื่นนอกจากหน้าจอ
    pub(crate) fn resolve(&self, project: &Settings, frames: i64) -> Result<Resolved, ExportError> {
        if self.options.container.is_sound() {
            if !self.options.check() {
                return Err(ExportError::Conflict("value out of range".into()));
            }
            let plan = plan(project, frames, self.options.clone(), None);
            if !plan.adjusted.is_empty() {
                return Err(ExportError::Conflict(plan.adjusted.join("\n")));
            }
            return Ok(Resolved {
                encoder: String::new(),
                backend: EncoderBackend::Software,
                size: FrameSize::new(plan.width, plan.height).ok_or(ExportError::BadSize)?,
                rate: plan.frame_rate,
                frames,
                sample_rate: plan.options.sample_rate.unwrap_or(project.sample_rate),
                bitrate: 0,
                bytes: plan.bytes,
                options: plan.options,
            });
        }
        let (name, (codec, backend)) = encoders::names()
            .find(|n| *n == self.encoder)
            .and_then(|n| Some((n, encoders::find(n)?)))
            .ok_or_else(|| ExportError::UnknownEncoder(self.encoder.clone()))?;
        if codec != self.options.codec || self.options.backend.is_some_and(|b| b != backend) {
            return Err(ExportError::Conflict(format!(
                "{name} does not match the chosen codec"
            )));
        }
        if !self.options.check() {
            return Err(ExportError::Conflict("value out of range".into()));
        }
        let status = [EncoderStatus {
            name,
            codec,
            backend,
            usable: true,
            detail: None,
        }];
        let plan = plan(project, frames, self.options.clone(), Some(&status));
        let size = FrameSize::new(plan.width, plan.height).ok_or(ExportError::BadSize)?;
        if plan.encoder.is_none() {
            return Err(ExportError::Conflict(format!(
                "{name} cannot make {size:?}"
            )));
        }
        if !plan.adjusted.is_empty() {
            return Err(ExportError::Conflict(plan.adjusted.join("\n")));
        }
        Ok(Resolved {
            encoder: self.encoder.clone(),
            backend,
            size,
            rate: plan.frame_rate,
            frames: plan.frames,
            sample_rate: plan.options.sample_rate.unwrap_or(project.sample_rate),
            bitrate: plan.bitrate,
            bytes: plan.bytes,
            options: plan.options,
        })
    }
}

impl Resolved {
    /// ชื่อ pixel format ที่ ffprobe ต้องเห็นในไฟล์
    pub fn pixels_in_file(&self) -> &'static str {
        if self.options.ten_bit {
            "yuv420p10le"
        } else {
            "yuv420p"
        }
    }

    fn effort_args(&self) -> &'static [&'static str] {
        use Effort::{Balanced, Best, Fast};
        match (self.backend, self.options.codec, self.options.effort) {
            (EncoderBackend::Nvenc, _, Fast) => &["-preset", "p2"],
            (EncoderBackend::Nvenc, _, Balanced) => &["-preset", "p5"],
            (EncoderBackend::Nvenc, _, Best) => &["-preset", "p7"],
            (EncoderBackend::Amf, _, Fast) => &["-quality", "speed"],
            (EncoderBackend::Amf, _, Balanced) => &["-quality", "balanced"],
            (EncoderBackend::Amf, _, Best) => &["-quality", "quality"],
            (EncoderBackend::QuickSync, _, Fast) => &["-preset", "faster"],
            (EncoderBackend::QuickSync, _, Balanced) => &["-preset", "medium"],
            (EncoderBackend::QuickSync, _, Best) => &["-preset", "slower"],
            (EncoderBackend::Software, Codec::H264, _) => &["-rc_mode", "bitrate"],
            (EncoderBackend::Software, Codec::H265, Fast) => {
                &["-kvazaar-params", "preset=ultrafast"]
            }
            (EncoderBackend::Software, Codec::H265, Balanced) => {
                &["-kvazaar-params", "preset=veryfast"]
            }
            (EncoderBackend::Software, Codec::H265, Best) => &["-kvazaar-params", "preset=fast"],
            (EncoderBackend::Software, Codec::Av1, Fast) => &["-preset", "11"],
            (EncoderBackend::Software, Codec::Av1, Balanced) => &["-preset", "9"],
            (EncoderBackend::Software, Codec::Av1, Best) => &["-preset", "6"],
        }
    }

    fn profile(&self) -> Option<&'static str> {
        let software = self.backend == EncoderBackend::Software;
        match (self.options.codec, self.options.profile) {
            (Codec::H264, Profile::Main) => Some("main"),
            (Codec::H264, _) => Some("high"),
            (Codec::H265, _) if software => None,
            (Codec::H265, _) if self.options.ten_bit => Some("main10"),
            (Codec::H265, _) => Some("main"),
            (Codec::Av1, _) => None,
        }
    }

    pub fn video_args(&self) -> Vec<String> {
        let mut args: Vec<String> = vec!["-c:v".into(), self.encoder.clone()];
        args.extend(self.effort_args().iter().map(ToString::to_string));
        match self.backend {
            EncoderBackend::Nvenc => args.extend(["-rc", "vbr"].map(Into::into)),
            EncoderBackend::Amf => args.extend(["-rc", "vbr_peak"].map(Into::into)),
            _ => {}
        }
        if let Some(profile) = self.profile() {
            args.extend(["-profile:v".into(), profile.into()]);
        }
        let software = self.backend == EncoderBackend::Software;
        let pixels = match (self.options.ten_bit, self.backend) {
            (true, EncoderBackend::Software) => "yuv420p10le",
            (true, _) => "p010le",
            (false, EncoderBackend::QuickSync) => "nv12",
            (false, _) => "yuv420p",
        };
        let keyframe_every = (u64::from(self.rate.num) * u64::from(self.options.keyframe_ms))
            .div_ceil(u64::from(self.rate.den) * 1000)
            .max(1);
        let mut pairs = vec![("-b:v", self.bitrate.to_string())];
        // SVT-AV1 ไม่รับเพดานในโหมดที่กำหนด Bitrate เฉลี่ย
        if !(software && self.options.codec == Codec::Av1) {
            pairs.push(("-maxrate", (self.bitrate * 3 / 2).to_string()));
            pairs.push(("-bufsize", (self.bitrate * 2).to_string()));
        }
        pairs.extend([
            ("-g", keyframe_every.to_string()),
            ("-pix_fmt", pixels.into()),
            ("-colorspace", "bt709".into()),
            ("-color_primaries", "bt709".into()),
            ("-color_trc", "bt709".into()),
            ("-color_range", "tv".into()),
        ]);
        for (name, value) in pairs {
            args.extend([name.into(), value]);
        }
        if self.options.codec == Codec::H265 && self.options.container != Container::Mkv {
            // โปรแกรมเล่นของ Apple และ Windows รู้จัก H.265 ใน MP4 จากชื่อนี้
            args.extend(["-tag:v", "hvc1"].map(Into::into));
        }
        args
    }

    pub fn muxer_args(&self) -> &'static [&'static str] {
        match self.options.container {
            Container::Mp4 => &["-movflags", "+faststart", "-f", "mp4"],
            Container::Mov => &["-movflags", "+faststart", "-f", "mov"],
            Container::Mkv => &["-f", "matroska"],
            Container::Mp3 => &["-f", "mp3"],
            Container::M4a => &["-movflags", "+faststart", "-f", "ipod"],
            // ไฟล์ที่เกิน 4 GB เปลี่ยนเป็น RF64 เอง
            Container::Wav => &["-rf64", "auto", "-f", "wav"],
            Container::Flac => &["-f", "flac"],
        }
    }

    /// Codec และชนิดไฟล์ของเสียง ซึ่งเป็นไฟล์ชั่วคราวถ้าส่งออกวิดีโอ
    pub fn audio_args(&self) -> Vec<String> {
        let mut args: Vec<String> = vec!["-c:a".into(), self.audio_encoder().into()];
        if !self.options.audio_codec.lossless() {
            args.extend(["-b:a".into(), format!("{}k", self.options.audio_kbps)]);
        }
        if self.options.container.is_sound() {
            args.extend(self.muxer_args().iter().map(ToString::to_string));
            return args;
        }
        let format = match self.options.audio_codec {
            AudioCodec::Aac => "mp4",
            AudioCodec::Pcm => "mov",
            AudioCodec::Opus | AudioCodec::Flac | AudioCodec::Mp3 => "matroska",
        };
        args.extend(["-f".into(), format.into()]);
        args
    }

    fn audio_encoder(&self) -> &'static str {
        match self.options.audio_codec {
            AudioCodec::Aac => "aac",
            AudioCodec::Opus => "libopus",
            AudioCodec::Flac => "flac",
            AudioCodec::Pcm => "pcm_s24le",
            AudioCodec::Mp3 => "libmp3lame",
        }
    }

    /// ชื่อ codec ที่ ffprobe ต้องเห็นในไฟล์ (ภาพ, เสียง)
    pub fn codecs_in_file(&self) -> (&'static str, &'static str) {
        let video = match self.options.codec {
            Codec::H264 => "h264",
            Codec::H265 => "hevc",
            Codec::Av1 => "av1",
        };
        let audio = match self.options.audio_codec {
            AudioCodec::Opus => "opus",
            AudioCodec::Mp3 => "mp3",
            _ => self.audio_encoder(),
        };
        (video, audio)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const PROJECT: Settings = Settings {
        width: 1920,
        height: 1080,
        frame_rate: FrameRate { num: 30, den: 1 },
        sample_rate: 48_000,
    };

    fn settings(encoder: &str, options: ExportOptions) -> ExportSettings {
        let codec = encoders::find(encoder).map_or(options.codec, |(codec, _)| codec);
        ExportSettings {
            output: PathBuf::new(),
            encoder: encoder.into(),
            range: None,
            options: ExportOptions { codec, ..options },
        }
    }

    #[test]
    fn bitrate_follows_size_quality_and_codec() {
        let resolve = |encoder: &str, quality| {
            let options = ExportOptions {
                quality,
                ..ExportOptions::default()
            };
            settings(encoder, options).resolve(&PROJECT, 1800)
        };
        let rate = |e, q| resolve(e, q).unwrap().bitrate;
        assert_eq!(rate("libopenh264", Quality::High), 9_953_280);
        assert_eq!(rate("av1_nvenc", Quality::Custom), 10_000_000);
        assert!(rate("hevc_nvenc", Quality::High) < rate("h264_nvenc", Quality::High));
        assert!(rate("libsvtav1", Quality::High) < rate("hevc_nvenc", Quality::High));
        assert!(rate("h264_nvenc", Quality::Small) < rate("h264_nvenc", Quality::Medium));
        assert_eq!(
            resolve("h264_amf", Quality::High).unwrap().bytes,
            76_089_600
        );
        assert!(resolve("libx264", Quality::High).is_err());
    }

    #[test]
    fn settings_that_do_not_fit_together_are_refused() {
        let refused = |encoder: &str, options: ExportOptions| {
            let result = settings(encoder, options).resolve(&PROJECT, 30);
            assert!(
                matches!(result, Err(ExportError::Conflict(_))),
                "{encoder} {result:?}"
            );
        };
        let normal = ExportOptions::default;
        refused(
            "libopenh264",
            ExportOptions {
                ten_bit: true,
                ..normal()
            },
        );
        refused(
            "libkvazaar",
            ExportOptions {
                ten_bit: true,
                ..normal()
            },
        );
        refused("av1_amf", normal());
        refused(
            "av1_nvenc",
            ExportOptions {
                container: Container::Mov,
                ..normal()
            },
        );
        refused(
            "h264_nvenc",
            ExportOptions {
                short_side: Some(4320),
                ..normal()
            },
        );
        refused(
            "h264_nvenc",
            ExportOptions {
                audio_codec: AudioCodec::Pcm,
                ..normal()
            },
        );
        refused(
            "h264_nvenc",
            ExportOptions {
                video_kbps: 0,
                ..normal()
            },
        );
        let mismatch = ExportOptions {
            backend: Some(EncoderBackend::Software),
            ..normal()
        };
        refused("h264_nvenc", mismatch);
    }
}
