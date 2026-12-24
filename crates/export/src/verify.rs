//! ตรวจไฟล์ที่เสร็จแล้วก่อนมอบให้ผู้ใช้

use crate::ExportError;
use serde::Deserialize;
use std::path::Path;
use ve_core::media::FrameRate;
use ve_media::decode::FrameSize;
use ve_media::{FfmpegTools, process};

#[derive(Deserialize)]
struct Probe {
    streams: Vec<Stream>,
}

#[derive(Deserialize)]
struct Stream {
    codec_type: String,
    width: Option<u32>,
    height: Option<u32>,
    nb_read_packets: Option<String>,
    duration: Option<String>,
}

pub struct Expected {
    pub size: FrameSize,
    pub rate: FrameRate,
    pub frames: i64,
    pub audio: bool,
}

pub fn check(tools: &FfmpegTools, path: &Path, expected: &Expected) -> Result<(), ExportError> {
    let bad = |what: String| Err(ExportError::BadResult(what));
    let mut cmd = process::command(&tools.ffprobe, ["-v", "error", "-count_packets"]);
    cmd.args([
        "-show_entries",
        "stream=codec_type,width,height,nb_read_packets,duration",
    ]);
    cmd.args(["-of", "json"]).arg(path);
    let probe: Probe = serde_json::from_slice(&process::run(cmd)?)
        .map_err(|e| ExportError::BadResult(e.to_string()))?;

    let find = |kind| probe.streams.iter().find(|s| s.codec_type == kind);
    let Some(video) = find("video") else {
        return bad("no video".into());
    };
    let size = (expected.size.width(), expected.size.height());
    if (video.width, video.height) != (Some(size.0), Some(size.1)) {
        return bad(format!("size {:?}x{:?}", video.width, video.height));
    }
    let frames = video.nb_read_packets.as_ref().and_then(|n| n.parse().ok());
    if frames != Some(expected.frames) {
        return bad(format!("{frames:?} frames, expected {}", expected.frames));
    }
    let frame = expected.rate.ticks(1).as_seconds();
    let wanted = expected.rate.ticks(expected.frames).as_seconds();
    let right_length = |s: &Stream, tolerance: f64| {
        let seconds = s.duration.as_ref().and_then(|d| d.parse::<f64>().ok());
        seconds.is_some_and(|d| (d - wanted).abs() <= tolerance)
    };
    if !right_length(video, frame) {
        return bad(format!(
            "video lasts {:?}s, expected {wanted}",
            video.duration
        ));
    }
    match find("audio") {
        // AAC เก็บเป็นก้อนละ 1024 sample
        Some(audio) if expected.audio && !right_length(audio, frame.max(0.05)) => {
            return bad(format!(
                "audio lasts {:?}s, expected {wanted}",
                audio.duration
            ));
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
