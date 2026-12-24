use crate::ExportError;
use serde::Deserialize;
use std::path::PathBuf;
use ts_rs::TS;
use ve_core::media::FrameRate;
use ve_media::decode::FrameSize;
use ve_media::encoders::{self, Codec, EncoderBackend};

const AUDIO_BITRATE: u64 = 192_000;
const MIN_SIDE: u32 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Quality {
    High,
    Medium,
    Small,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ExportSettings {
    #[ts(type = "string")]
    pub output: PathBuf,
    pub width: u32,
    pub height: u32,
    pub quality: Quality,
    /// ชื่อ encoder ของ FFmpeg จาก `EncoderStatus`
    pub encoder: String,
}

impl ExportSettings {
    pub(crate) fn size(&self) -> Result<FrameSize, ExportError> {
        let size = FrameSize::new(self.width, self.height).ok_or(ExportError::BadSize)?;
        if self.width.min(self.height) < MIN_SIDE {
            return Err(ExportError::BadSize);
        }
        Ok(size)
    }

    fn codec(&self) -> Result<(Codec, EncoderBackend), ExportError> {
        encoders::find(&self.encoder)
            .filter(|(codec, _)| *codec != Codec::Av1)
            .ok_or_else(|| ExportError::UnknownEncoder(self.encoder.clone()))
    }

    /// บิตต่อวินาทีของภาพ คิดจากจำนวนพิกเซล จึงประเมินขนาดไฟล์ล่วงหน้าได้
    pub fn video_bitrate(&self, rate: FrameRate) -> Result<u64, ExportError> {
        let per_pixel = match self.quality {
            Quality::High => 0.16,
            Quality::Medium => 0.09,
            Quality::Small => 0.045,
        };
        let codec = match self.codec()?.0 {
            Codec::H265 => 0.65,
            _ => 1.0,
        };
        let fps = f64::from(rate.num) / f64::from(rate.den);
        let pixels = f64::from(self.width) * f64::from(self.height) * fps;
        Ok(((pixels * per_pixel * codec) as u64).max(200_000))
    }

    pub fn estimated_bytes(&self, rate: FrameRate, frames: i64) -> Result<u64, ExportError> {
        let seconds = rate.ticks(frames).as_seconds();
        let bits = self.video_bitrate(rate)? + AUDIO_BITRATE;
        Ok((bits as f64 * seconds / 8.0) as u64)
    }

    pub(crate) fn encoder_args(&self, rate: FrameRate) -> Result<Vec<String>, ExportError> {
        let (codec, backend) = self.codec()?;
        let bitrate = self.video_bitrate(rate)?;
        let keyframe_every = (rate.num * 2).div_ceil(rate.den);
        let mut args: Vec<String> = ["-c:v", &self.encoder].map(Into::into).into();
        let specific: &[&str] = match backend {
            EncoderBackend::Nvenc => &["-preset", "p5", "-rc", "vbr"],
            EncoderBackend::Amf => &["-quality", "quality", "-rc", "vbr_peak"],
            EncoderBackend::QuickSync => &["-preset", "medium"],
            EncoderBackend::Software if codec == Codec::H264 => &["-rc_mode", "bitrate"],
            EncoderBackend::Software => &["-kvazaar-params", "preset=veryfast"],
        };
        args.extend(specific.iter().map(ToString::to_string));
        let pixels = match backend {
            EncoderBackend::QuickSync => "nv12",
            _ => "yuv420p",
        };
        for (name, value) in [
            ("-b:v", bitrate.to_string()),
            ("-maxrate", (bitrate * 3 / 2).to_string()),
            ("-bufsize", (bitrate * 2).to_string()),
            ("-g", keyframe_every.to_string()),
            ("-pix_fmt", pixels.into()),
            ("-colorspace", "bt709".into()),
            ("-color_primaries", "bt709".into()),
            ("-color_trc", "bt709".into()),
            ("-color_range", "tv".into()),
        ] {
            args.extend([name.into(), value]);
        }
        if codec == Codec::H265 {
            // โปรแกรมเล่นของ Apple และ Windows รู้จัก H.265 ใน MP4 จากชื่อนี้
            args.extend(["-tag:v", "hvc1"].map(Into::into));
        }
        Ok(args)
    }

    pub(crate) fn audio_args() -> [String; 4] {
        ["-c:a", "aac", "-b:a", &AUDIO_BITRATE.to_string()].map(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitrate_follows_size_quality_and_codec() {
        let fps = FrameRate { num: 30, den: 1 };
        let settings = |encoder: &str, quality| ExportSettings {
            output: PathBuf::new(),
            width: 1920,
            height: 1080,
            quality,
            encoder: encoder.into(),
        };
        let rate = |e, q| settings(e, q).video_bitrate(fps).unwrap();
        assert_eq!(rate("libopenh264", Quality::High), 9_953_280);
        assert!(rate("hevc_nvenc", Quality::High) < rate("h264_nvenc", Quality::High));
        assert!(rate("h264_nvenc", Quality::Small) < rate("h264_nvenc", Quality::Medium));
        let bytes = settings("h264_amf", Quality::High).estimated_bytes(fps, 1800);
        assert_eq!(bytes.unwrap(), 76_089_600);
        assert!(
            settings("libx264", Quality::High)
                .video_bitrate(fps)
                .is_err()
        );
        assert!(
            settings("av1_nvenc", Quality::High)
                .video_bitrate(fps)
                .is_err()
        );
    }
}
