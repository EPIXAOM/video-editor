use crate::{FfmpegTools, MediaError, Result, process};
use serde_json::Value;
use std::path::Path;
use ve_core::Ticks;
use ve_core::media::{AudioInfo, FrameRate, MediaInfo, MediaKind, VideoInfo};

pub fn probe(tools: &FfmpegTools, path: &Path) -> Result<MediaInfo> {
    if !path.is_file() {
        return Err(MediaError::FileMissing(path.to_owned()));
    }
    let mut cmd = process::command(
        &tools.ffprobe,
        [
            "-v",
            "error",
            "-of",
            "json",
            "-show_format",
            "-show_streams",
        ],
    );
    cmd.arg("-i").arg(path);
    parse(&process::run(cmd)?)
}

fn parse(json: &[u8]) -> Result<MediaInfo> {
    let root: Value =
        serde_json::from_slice(json).map_err(|e| MediaError::BadProbe(e.to_string()))?;
    let streams = root["streams"].as_array().map_or(&[][..], Vec::as_slice);
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let number = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(0);

    // ปกเพลงถูกรายงานเป็น video stream ด้วย ต้องไม่นับเป็นวิดีโอ
    let video = streams
        .iter()
        .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1)
        .map(|s| {
            let (width, height) = displayed_size(s, number(&s["width"]), number(&s["height"]));
            VideoInfo {
                codec: text(&s["codec_name"]),
                width,
                height,
                frame_rate: ["avg_frame_rate", "r_frame_rate"]
                    .iter()
                    .find_map(|k| FrameRate::parse(s[*k].as_str()?)),
                pixel_format: text(&s["pix_fmt"]),
            }
        });
    // ลำดับเดียวกับ `0:a:N` ของ FFmpeg
    let mut sounds = streams
        .iter()
        .filter(|s| s["codec_type"] == "audio")
        .map(|s| AudioInfo {
            codec: text(&s["codec_name"]),
            sample_rate: s["sample_rate"]
                .as_str()
                .and_then(|t| t.parse().ok())
                .unwrap_or(0),
            channels: number(&s["channels"]),
            title: track_title(&s["tags"]),
        });
    let audio = sounds.next();
    let more_audio = Some(sounds.collect());
    if video.is_none() && audio.is_none() {
        return Err(MediaError::BadProbe("no audio or video stream".into()));
    }
    let container = text(&root["format"]["format_name"]);
    let kind = if video.is_none() {
        MediaKind::Audio
    } else if container == "image2" || container.ends_with("_pipe") {
        MediaKind::Image
    } else {
        MediaKind::Video
    };
    let duration = root["format"]["duration"]
        .as_str()
        .and_then(|t| t.parse::<f64>().ok())
        .filter(|seconds| kind != MediaKind::Image && *seconds > 0.0)
        .map(Ticks::from_seconds);
    Ok(MediaInfo {
        kind,
        container,
        duration,
        video,
        audio,
        more_audio,
    })
}

/// MP4 เก็บชื่อแทร็กไว้ใน `handler_name` ซึ่งส่วนใหญ่เป็นชื่อกลาง ๆ ที่ไม่บอกอะไร
fn track_title(tags: &Value) -> Option<String> {
    const MAX: usize = 60;
    let known = |key: &str| {
        let tag = tags.as_object()?.iter();
        let mut tag = tag.filter(|(k, _)| k.eq_ignore_ascii_case(key));
        let text = tag.next()?.1.as_str()?.trim();
        let generic = text.is_empty()
            || text.to_ascii_lowercase().contains("handler")
            || text.starts_with("Core Media");
        (!generic).then(|| text.chars().take(MAX).collect())
    };
    known("title").or_else(|| known("handler_name"))
}

/// มือถือถ่ายแนวตั้งโดยเก็บภาพแนวนอนแล้วบอกให้หมุน จึงต้องสลับด้าน
fn displayed_size(stream: &Value, width: u32, height: u32) -> (u32, u32) {
    let quarter_turn = stream["side_data_list"]
        .as_array()
        .and_then(|list| list.iter().find_map(|d| d["rotation"].as_i64()))
        .is_some_and(|degrees| degrees % 180 != 0);
    if quarter_turn {
        (height, width)
    } else {
        (width, height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotated_phone_video_reports_the_visible_size() {
        let json =
            br#"{"streams":[{"codec_type":"video","codec_name":"h264","width":1920,"height":1080,
            "side_data_list":[{"side_data_type":"Display Matrix","rotation":-90}]}],
            "format":{"format_name":"mov,mp4,m4a,3gp,3g2,mj2","duration":"1.0"}}"#;
        let video = parse(json).unwrap().video.unwrap();
        assert_eq!((video.width, video.height), (1080, 1920));
    }

    #[test]
    fn still_image_has_no_duration() {
        let json =
            br#"{"streams":[{"codec_type":"video","codec_name":"mjpeg","width":10,"height":10}],
            "format":{"format_name":"image2","duration":"0.04"}}"#;
        let info = parse(json).unwrap();
        assert_eq!((info.kind, info.duration), (MediaKind::Image, None));
    }

    #[test]
    fn cover_art_is_not_video() {
        let json = br#"{"streams":[
            {"codec_type":"video","codec_name":"mjpeg","disposition":{"attached_pic":1}},
            {"codec_type":"audio","codec_name":"mp3","sample_rate":"44100","channels":2}],
            "format":{"format_name":"mp3","duration":"3.5"}}"#;
        let info = parse(json).unwrap();
        assert!(info.video.is_none());
        assert_eq!(info.audio.unwrap().sample_rate, 44100);
        assert_eq!(info.kind, MediaKind::Audio);
        assert_eq!(info.duration, Some(Ticks(Ticks::PER_SECOND * 7 / 2)));
    }

    #[test]
    fn every_sound_of_a_recording_is_listed_with_its_name() {
        let json = br#"{"streams":[
            {"codec_type":"video","codec_name":"h264"},
            {"codec_type":"audio","codec_name":"aac","sample_rate":"48000","channels":2,"tags":{"handler_name":"SoundHandler"}},
            {"codec_type":"audio","codec_name":"aac","sample_rate":"48000","channels":1,"tags":{"title":"Mic"}},
            {"codec_type":"audio","codec_name":"aac","sample_rate":"48000","channels":2,"tags":{"handler_name":"Game"}}],
            "format":{"format_name":"mov","duration":"3.5"}}"#;
        let info = parse(json).unwrap();
        let sounds: Vec<_> = info
            .sounds()
            .map(|s| (s.channels, s.title.as_deref()))
            .collect();
        assert_eq!(sounds, [(2, None), (1, Some("Mic")), (2, Some("Game"))]);
    }

    #[test]
    fn file_without_streams_is_an_error() {
        assert!(matches!(
            parse(br#"{"format":{}}"#),
            Err(MediaError::BadProbe(_))
        ));
    }
}
