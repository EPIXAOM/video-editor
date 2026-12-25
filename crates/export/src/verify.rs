//! ตรวจไฟล์ที่เสร็จแล้วก่อนมอบให้ผู้ใช้

use crate::ExportError;
use crate::settings::Resolved;
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use ve_media::{FfmpegTools, process};

#[derive(Deserialize)]
struct Probe {
    streams: Vec<Stream>,
}

#[derive(Deserialize)]
struct Stream {
    codec_type: String,
    codec_name: Option<String>,
    pix_fmt: Option<String>,
    sample_rate: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
    nb_read_packets: Option<String>,
    duration: Option<String>,
    #[serde(default)]
    tags: HashMap<String, String>,
}

impl Stream {
    /// MKV ไม่มีช่องความยาวของแต่ละ stream แต่เขียนไว้ใน tag เป็น ชั่วโมง:นาที:วินาที
    fn seconds(&self) -> Option<f64> {
        if let Some(seconds) = &self.duration {
            return seconds.parse().ok();
        }
        let mut total = 0.0;
        for part in self.tags.get("DURATION")?.split(':') {
            total = total * 60.0 + part.parse::<f64>().ok()?;
        }
        Some(total)
    }
}

pub struct Expected<'a> {
    pub file: &'a Resolved,
    /// ความยาวของ Timeline
    pub seconds: f64,
    pub audio: bool,
}

pub fn check(tools: &FfmpegTools, path: &Path, expected: &Expected<'_>) -> Result<(), ExportError> {
    let bad = |what: String| Err(ExportError::BadResult(what));
    let mut cmd = process::command(&tools.ffprobe, ["-v", "error", "-count_packets"]);
    cmd.args([
        "-show_entries",
        "stream=codec_type,codec_name,pix_fmt,sample_rate,width,height,nb_read_packets,duration:stream_tags=DURATION",
    ]);
    cmd.args(["-of", "json"]).arg(path);
    let probe: Probe = serde_json::from_slice(&process::run(cmd)?)
        .map_err(|e| ExportError::BadResult(e.to_string()))?;

    let file = expected.file;
    let (video_codec, audio_codec) = file.codecs_in_file();
    let find = |kind| probe.streams.iter().find(|s| s.codec_type == kind);
    if file.options.container.is_sound() {
        if find("video").is_some() {
            return bad("a picture in a sound file".into());
        }
    } else if let Err(what) = check_video(file, video_codec, find("video")) {
        return bad(what);
    }
    match find("audio") {
        // AAC เก็บเป็นก้อนละ 1024 sample ส่วน MP3 เติมหัวท้ายเป็นก้อนละ 1152
        Some(audio) if expected.audio => {
            let rate = file.sample_rate.to_string();
            if (audio.codec_name.as_deref(), audio.sample_rate.as_ref())
                != (Some(audio_codec), Some(&rate))
            {
                return bad(format!(
                    "audio is {:?} {:?}",
                    audio.codec_name, audio.sample_rate
                ));
            }
            if !right_length(
                audio,
                expected.seconds,
                if audio_codec == "mp3" { 0.12 } else { 0.05 },
            ) {
                return bad(format!(
                    "audio lasts {:?}s, expected {}",
                    audio.seconds(),
                    expected.seconds
                ));
            }
        }
        None if expected.audio => return bad("no audio".into()),
        _ => {}
    }

    // ถอดรหัสช่วงต้นและท้ายจริง โดยถือว่าข้อผิดพลาดใด ๆ คือไม่ผ่าน
    for part in [["-t", "2"], ["-sseof", "-2"]] {
        let strict = [
            "-v",
            "error",
            "-nostdin",
            "-xerror",
            "-err_detect",
            "explode",
        ];
        let mut cmd = process::command(&tools.ffmpeg, strict);
        cmd.args(part).arg("-i").arg(path);
        cmd.args(["-f", "null", "-"]);
        process::run(cmd).map_err(|e| ExportError::BadResult(e.to_string()))?;
    }
    Ok(())
}

fn right_length(s: &Stream, wanted: f64, tolerance: f64) -> bool {
    s.seconds().is_some_and(|d| (d - wanted).abs() <= tolerance)
}

fn check_video(file: &Resolved, video_codec: &str, video: Option<&Stream>) -> Result<(), String> {
    let Some(video) = video else {
        return Err("no video".into());
    };
    let pixels = file.pixels_in_file();
    if (video.codec_name.as_deref(), video.pix_fmt.as_deref()) != (Some(video_codec), Some(pixels))
    {
        return Err(format!(
            "video is {:?} {:?}",
            video.codec_name, video.pix_fmt
        ));
    }
    let size = (file.size.width(), file.size.height());
    if (video.width, video.height) != (Some(size.0), Some(size.1)) {
        return Err(format!("size {:?}x{:?}", video.width, video.height));
    }
    let frames = video.nb_read_packets.as_ref().and_then(|n| n.parse().ok());
    if frames != Some(file.frames) {
        return Err(format!("{frames:?} frames, expected {}", file.frames));
    }
    let frame = file.rate.ticks(1).as_seconds();
    let wanted = file.rate.ticks(file.frames).as_seconds();
    if !right_length(video, wanted, frame) {
        return Err(format!(
            "video lasts {:?}s, expected {wanted}",
            video.seconds()
        ));
    }
    Ok(())
}
