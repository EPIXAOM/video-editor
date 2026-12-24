//! นำเข้าไฟล์จริงทุกรูปแบบที่ประกาศว่ารองรับ
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use ve_core::media::MediaKind;
use ve_media::import::{inspect, inspect_all};
use ve_media::relink::{files_in, find_moved};
use ve_media::{FfmpegTools, MediaError, thumbnail};

static TOOLS: LazyLock<FfmpegTools> =
    LazyLock::new(|| FfmpegTools::locate(None).expect("run scripts/fetch-ffmpeg.ps1 first"));

fn temp(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn make(path: &Path, args: &[&str]) {
    let output = Command::new(&TOOLS.ffmpeg)
        .args(["-v", "error", "-y"])
        .args(args)
        .arg(path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

const VIDEO: &str = "testsrc2=s=320x180:r=25:d=1";
const TONE: &str = "sine=d=1:r=44100";

#[test]
fn every_supported_format_imports_with_a_thumbnail() {
    let dir = temp("formats");
    let cache = dir.join("cache");
    let cases: [(&str, MediaKind, &[&str]); 14] = [
        ("a.mp4", MediaKind::Video, &["-c:v", "libopenh264"]),
        ("a.mkv", MediaKind::Video, &["-c:v", "libopenh264"]),
        ("a.mov", MediaKind::Video, &["-c:v", "libopenh264"]),
        ("a.avi", MediaKind::Video, &["-c:v", "mpeg4"]),
        ("a.webm", MediaKind::Video, &["-c:v", "libvpx-vp9"]),
        ("a.gif", MediaKind::Video, &[]),
        ("a.mp3", MediaKind::Audio, &[]),
        ("a.wav", MediaKind::Audio, &[]),
        ("a.flac", MediaKind::Audio, &[]),
        ("a.aac", MediaKind::Audio, &[]),
        ("a.png", MediaKind::Image, &["-frames:v", "1"]),
        ("a.jpg", MediaKind::Image, &["-frames:v", "1"]),
        ("a.JPEG", MediaKind::Image, &["-frames:v", "1"]),
        ("a.webp", MediaKind::Image, &["-frames:v", "1"]),
    ];
    for (name, kind, extra) in cases {
        let path = dir.join(name);
        let source = if kind == MediaKind::Audio {
            TONE
        } else {
            VIDEO
        };
        let mut args = vec!["-f", "lavfi", "-i", source];
        args.extend(extra);
        make(&path, &args);

        let media = inspect(&TOOLS, &path).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(media.info.kind, kind, "{name}");
        assert_eq!(
            media.info.duration.is_some(),
            kind != MediaKind::Image,
            "{name}"
        );
        let thumb = thumbnail::load_or_create(&TOOLS, &media, &cache);
        if kind == MediaKind::Audio {
            assert!(matches!(thumb, Err(MediaError::NoVideo(_))), "{name}");
        } else {
            assert!(
                thumb.unwrap().starts_with(&[0xFF, 0xD8]),
                "{name} is not a JPEG"
            );
        }
    }
}

#[test]
fn thumbnail_comes_from_cache_when_the_file_is_gone() {
    let dir = temp("thumb-cache");
    let path = dir.join("คลิป.mp4");
    make(&path, &["-f", "lavfi", "-i", VIDEO, "-c:v", "libopenh264"]);
    let media = inspect(&TOOLS, &path).unwrap();
    let first = thumbnail::load_or_create(&TOOLS, &media, &dir.join("cache")).unwrap();
    std::fs::remove_file(&path).unwrap();
    let again = thumbnail::load_or_create(&TOOLS, &media, &dir.join("cache")).unwrap();
    assert_eq!(first, again);
    let fresh = thumbnail::load_or_create(&TOOLS, &media, &dir.join("other"));
    assert!(matches!(fresh, Err(MediaError::FileMissing(_))));
}

#[test]
fn one_bad_file_does_not_stop_the_others() {
    let dir = temp("mixed");
    let good = dir.join("ดี 🎬 & 'x'.wav");
    make(&good, &["-f", "lavfi", "-i", TONE]);
    let broken = dir.join("เสีย.mp4");
    std::fs::write(&broken, b"not a video").unwrap();
    let text = dir.join("โน้ต.txt");
    std::fs::write(&text, b"hello").unwrap();
    let paths = vec![broken, good, text, dir.clone(), dir.join("ไม่มี.mp4")];

    let done = std::sync::atomic::AtomicUsize::new(0);
    let results = inspect_all(&TOOLS, paths.clone(), 4, &AtomicBool::new(false), |_| {
        done.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();
    assert_eq!(done.into_inner(), 5);
    let order: Vec<_> = results.iter().map(|(p, _)| p.clone()).collect();
    assert_eq!(order, paths);
    let codes: Vec<_> = results
        .iter()
        .map(|(_, r)| r.as_ref().err().map(MediaError::code))
        .collect();
    let expected = [
        "FFMPEG_FAILED",
        "",
        "UNSUPPORTED_TYPE",
        "IS_FOLDER",
        "MEDIA_MISSING",
    ];
    assert_eq!(codes, expected.map(|c| (!c.is_empty()).then_some(c)));
}

#[test]
fn cancelling_returns_nothing() {
    let dir = temp("cancel");
    let path = dir.join("a.wav");
    make(&path, &["-f", "lavfi", "-i", TONE]);
    let cancel = AtomicBool::new(false);
    let result = inspect_all(&TOOLS, vec![path; 60], 4, &cancel, |done| {
        if done == 3 {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    assert!(result.is_none());
}

#[test]
fn moved_files_are_found_by_content_not_only_by_name() {
    let dir = temp("moved");
    let old = dir.join("เดิม/ทริป");
    std::fs::create_dir_all(old.join("วันที่ 1")).unwrap();
    std::fs::create_dir_all(old.join("วันที่ 2")).unwrap();
    let names = ["วันที่ 1/A.png", "วันที่ 1/B.png", "วันที่ 2/A.png", "หาย.png"];
    for (index, name) in names.iter().enumerate() {
        let picture = format!("testsrc2=s=64x64:d={}", index + 1);
        make(
            &old.join(name),
            &[
                "-f",
                "lavfi",
                "-ss",
                &index.to_string(),
                "-i",
                &picture,
                "-frames:v",
                "1",
            ],
        );
    }
    let cancel = AtomicBool::new(false);
    std::fs::write(old.join("อ่านก่อน.txt"), "x").unwrap();
    let files = files_in(&dir, &cancel);
    assert_eq!(files.len(), 4, "text files are left out");
    let media: Vec<_> = names
        .iter()
        .map(|n| inspect(&TOOLS, &old.join(n)).unwrap())
        .collect();

    // ย้ายทั้งโฟลเดอร์ไปที่ใหม่ แล้วจัดไฟล์หนึ่งใหม่ และแทนไฟล์หนึ่งด้วยเนื้อหาอื่น
    let new = dir.join("ใหม่");
    std::fs::rename(dir.join("เดิม"), &new).unwrap();
    std::fs::create_dir_all(new.join("ทริป/วันที่ 1/ย่อย")).unwrap();
    std::fs::rename(new.join("ทริป/วันที่ 1/B.png"), new.join("ทริป/วันที่ 1/ย่อย/B.png")).unwrap();
    std::fs::write(new.join("ทริป/หาย.png"), "different").unwrap();
    let chosen = new.join("ทริป").join(names[0]);
    let found = find_moved(&media[1..], &media[0].path, &chosen, &cancel);
    let paths: Vec<_> = found.iter().map(|m| (m.id, m.path.clone())).collect();
    assert_eq!(
        paths,
        [
            (media[1].id, new.join("ทริป/วันที่ 1/ย่อย/B.png")),
            (media[2].id, new.join("ทริป/วันที่ 2/A.png")),
        ]
    );
}
