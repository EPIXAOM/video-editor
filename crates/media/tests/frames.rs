//! ทดสอบกับ FFmpeg จริง ต้องรัน scripts/fetch-ffmpeg.ps1 ก่อน
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::LazyLock;
use ve_core::media::{FrameRate, MediaKind};
use ve_media::decode::{FrameSize, FrameStream, extract_frame};
use ve_media::probe::probe;
use ve_media::{FfmpegTools, MediaError, test_pattern};

const SECONDS: u32 = 4;
const FPS30: FrameRate = FrameRate { num: 30, den: 1 };

static TOOLS: LazyLock<FfmpegTools> =
    LazyLock::new(|| FfmpegTools::locate(None).expect("run scripts/fetch-ffmpeg.ps1 first"));

fn fixture(name: &str, encoder: &[&str]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join(name);
    test_pattern::generate(&TOOLS, &path, SECONDS, encoder).unwrap();
    path
}

// ชื่อไฟล์ตั้งใจให้มีไทย เว้นวรรค emoji และอักขระพิเศษ
static H264: LazyLock<PathBuf> = LazyLock::new(|| {
    fixture(
        "คลิป ทดสอบ 🎬 & 100% 'h264'.mp4",
        &["-c:v", "libopenh264", "-b:v", "12M", "-g", "250"],
    )
});
static B_FRAMES: LazyLock<PathBuf> = LazyLock::new(|| {
    fixture(
        "b-frames.mp4",
        &["-c:v", "mpeg4", "-b:v", "20M", "-bf", "2", "-g", "60"],
    )
});

fn size() -> FrameSize {
    FrameSize::new(960, 540).unwrap()
}

#[test]
fn probe_reads_real_values() {
    let info = probe(&TOOLS, &H264).unwrap();
    let video = info.video.unwrap();
    assert_eq!((video.width, video.height), (1920, 1080));
    assert_eq!(video.codec, "h264");
    assert_eq!(video.frame_rate, Some(FPS30));
    assert_eq!(info.audio.unwrap().sample_rate, 48000);
    assert_eq!(info.kind, MediaKind::Video);
    assert!((info.duration.unwrap().as_seconds() - f64::from(SECONDS)).abs() < 0.1);
}

#[test]
fn stream_returns_every_frame_in_order() {
    for path in [&*H264, &*B_FRAMES] {
        let mut stream = FrameStream::open(&TOOLS, path, size(), FPS30).unwrap();
        let mut seen = Vec::new();
        let mut buffer = Vec::new();
        while stream.read_into(&mut buffer).unwrap() {
            seen.push(test_pattern::read_index(&buffer, 960));
            buffer.clear();
        }
        assert_eq!(seen, (0..SECONDS * 30).collect::<Vec<_>>(), "{path:?}");
    }
}

#[test]
fn seek_lands_on_the_exact_frame() {
    for path in [&*H264, &*B_FRAMES] {
        for wanted in [0_u32, 1, 29, 30, 61, 89, 119] {
            let seconds = (f64::from(wanted) - 0.5) / 30.0;
            let frame = extract_frame(&TOOLS, path, seconds, size()).unwrap();
            assert_eq!(test_pattern::read_index(&frame, 960), wanted, "{path:?}");
        }
    }
}

#[test]
fn seek_past_the_end_is_a_clear_error() {
    let result = extract_frame(&TOOLS, &H264, 99.0, size());
    assert!(
        matches!(result, Err(MediaError::NoFrame { .. })),
        "{result:?}"
    );
}

#[test]
fn missing_and_broken_files_are_different_errors() {
    let missing = probe(&TOOLS, &PathBuf::from("Z:/none.mp4"));
    assert!(matches!(missing, Err(MediaError::FileMissing(_))));

    let broken = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("broken.mp4");
    std::fs::write(&broken, b"this is not a video").unwrap();
    assert!(matches!(
        probe(&TOOLS, &broken),
        Err(MediaError::Failed { .. })
    ));
}
