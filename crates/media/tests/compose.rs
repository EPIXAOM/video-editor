//! ซ้อนหลาย track ตำแหน่ง ขนาด การหมุน การตัดขอบ ความทึบ และ Keyframe ด้วยไฟล์จริง
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::{Arc, LazyLock};
use uuid::Uuid;
use ve_core::media::{FrameRate, MediaRef};
use ve_core::timeline::{ClipId, TrackKind};
use ve_core::transform::ParamKind;
use ve_core::{Command, History, Project, Settings, TimelineCommand as T};
use ve_media::decode::{FrameSize, FrameStream, PreviewQuality};
use ve_media::timeline_video::TimelineVideo;
use ve_media::{FfmpegTools, probe};

const FPS30: FrameRate = FrameRate { num: 30, den: 1 };

static TOOLS: LazyLock<FfmpegTools> =
    LazyLock::new(|| FfmpegTools::locate(None).expect("run scripts/fetch-ffmpeg.ps1 first"));

fn file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

/// สร้างไฟล์จาก filter ของ FFmpeg ไฟล์ภาพเก็บแบบไม่สูญเสีย ผลจึงเหมือนเดิมทุกครั้ง
fn generate(graph: &str, output: &[&str], name: &str) -> PathBuf {
    let path = file(name);
    let status = Process::new(&TOOLS.ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", graph])
        .args(output)
        .arg(&path)
        .status();
    assert!(status.unwrap().success(), "{name}");
    path
}

static WIDE: LazyLock<PathBuf> =
    LazyLock::new(|| generate("testsrc2=s=640x360:r=30:d=2", &["-c:v", "ffv1"], "wide.mkv"));
static NARROW: LazyLock<PathBuf> = LazyLock::new(|| {
    generate(
        "testsrc=s=320x240:r=30:d=2",
        &["-c:v", "ffv1"],
        "narrow 4x3.mkv",
    )
});
static TALL: LazyLock<PathBuf> = LazyLock::new(|| {
    generate(
        "smptebars=s=360x640:r=30:d=2",
        &["-c:v", "ffv1"],
        "phone.mkv",
    )
});
static RED: LazyLock<PathBuf> = LazyLock::new(|| {
    generate(
        "color=c=red:s=640x360:r=30:d=2",
        &["-c:v", "ffv1"],
        "red.mkv",
    )
});
static WHITE: LazyLock<PathBuf> = LazyLock::new(|| {
    generate(
        "color=c=white:s=640x360:r=30:d=2",
        &["-c:v", "ffv1"],
        "white.mkv",
    )
});
static BLACK: LazyLock<PathBuf> = LazyLock::new(|| {
    generate(
        "color=c=black:s=640x360:r=30:d=2",
        &["-c:v", "ffv1"],
        "black.mkv",
    )
});
/// วงกลมสีเหลืองบนพื้นโปร่งใส ใต้ส่วนโปร่งใสเป็นสีแดง เพื่อพิสูจน์ว่าไม่ถูกแสดง
static LOGO: LazyLock<PathBuf> = LazyLock::new(|| {
    generate(
        "color=c=red:s=120x120,format=rgba,geq=r=255:g='if(lt(hypot(X-60,Y-60),50),255,0)':b=0:a='if(lt(hypot(X-60,Y-60),50),255,0)'",
        &["-frames:v", "1"],
        "logo.png",
    )
});

fn history(width: u32, height: u32) -> History {
    let settings = Settings {
        width,
        height,
        frame_rate: FPS30,
        sample_rate: 48_000,
    };
    History::opened(Project::new("t".into(), settings).unwrap())
}

fn run(h: &mut History, command: T) {
    h.apply(Command::Timeline(command)).unwrap();
}

/// วางไฟล์ที่ต้นของ track ภาพลำดับที่ `track` (0 คือล่างสุด) สร้าง track เพิ่มถ้ายังไม่มี
fn put(h: &mut History, path: &Path, track: usize) -> ClipId {
    let media = MediaRef {
        id: Uuid::new_v4(),
        path: path.to_path_buf(),
        size_bytes: 0,
        fingerprint: String::new(),
        info: probe::probe(&TOOLS, path).unwrap(),
    };
    let id = media.id;
    h.apply(Command::AddMedia(vec![media])).unwrap();
    let visual = |h: &History| {
        h.current()
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Visual)
            .map(|t| t.id)
            .collect::<Vec<_>>()
    };
    while visual(h).len() <= track {
        run(
            h,
            T::AddTrack {
                kind: TrackKind::Visual,
            },
        );
    }
    let target = visual(h)[track];
    run(
        h,
        T::Place {
            media: vec![id],
            at: Some(0),
            track: Some(target),
            mode: Some(ve_core::edit::PlaceMode::Overwrite),
        },
    );
    let project = h.current();
    project.find_track(target).unwrap().clips[0].id
}

fn set(h: &mut History, clip: ClipId, param: ParamKind, value: f64) {
    run(
        h,
        T::SetParam {
            clips: vec![clip],
            param,
            value,
            frame: 0,
        },
    );
}

fn render(project: &Arc<Project>, size: FrameSize, from: i64, count: usize) -> Vec<Vec<u8>> {
    let mut video = TimelineVideo::new(TOOLS.clone(), project.clone(), size, from);
    (0..count)
        .map(|_| {
            let mut frame = Vec::new();
            video.read_into(&mut frame).unwrap();
            frame
        })
        .collect()
}

fn luma(frame: &[u8], size: FrameSize, x: u32, y: u32) -> u8 {
    frame[(y * size.width() + x) as usize]
}

#[test]
fn one_track_projects_look_exactly_like_v0_1() {
    // v0.1 มี track ภาพ track เดียว ภาพพอดีกรอบพร้อมขอบดำ ต้องได้ byte เดิมทุกตัว
    for path in [&*WIDE, &*NARROW, &*TALL] {
        let mut h = history(1920, 1080);
        put(&mut h, path, 0);
        let project = h.current();
        let size = FrameSize::preview(&project.settings, PreviewQuality::Half);
        let new = render(&project, size, 5, 3);
        let mut old = FrameStream::at(&TOOLS, path, FPS30.ticks(5), size, FPS30).unwrap();
        for (n, frame) in new.iter().enumerate() {
            let mut expected = Vec::new();
            assert!(old.read_into(&mut expected).unwrap());
            assert!(frame == &expected, "{} frame {n}", path.display());
        }
    }
}

#[test]
fn lower_tracks_show_through_bars_and_transparent_pictures() {
    let mut h = history(640, 360);
    put(&mut h, &RED, 0);
    put(&mut h, &NARROW, 1);
    let logo = put(&mut h, &LOGO, 2);
    set(&mut h, logo, ParamKind::Scale, 50.0);
    set(&mut h, logo, ParamKind::X, -250.0);
    let project = h.current();
    let size = FrameSize::preview(&project.settings, PreviewQuality::Full);
    let frame = &render(&project, size, 0, 1)[0];
    let red = luma(frame, size, 10, 350);
    // แดงใน BT.709 ช่วงจำกัด Y ประมาณ 63
    assert!((60..=66).contains(&red), "{red}");
    // ภาพ 4:3 อยู่กลาง ขอบข้างเห็นสีแดงของ track ล่าง
    assert_eq!(luma(frame, size, 600, 180), red);
    assert_ne!(luma(frame, size, 320, 180), red);
    // โลโก้ย่อครึ่งอยู่ซ้าย กลางวงเป็นสีเหลือง มุมโปร่งใสยังเป็นสีแดง
    let yellow = luma(frame, size, 70, 180);
    assert!(yellow > 200, "{yellow}");
    // โลโก้ขยายพอดีความสูง 360 แล้วย่อครึ่ง กล่องกว้าง 180 วงกลมรัศมี 75
    assert_eq!(luma(frame, size, 10, 260), red);
}

#[test]
fn keyframed_opacity_fades_at_start_middle_and_end() {
    let mut h = history(640, 360);
    put(&mut h, &WHITE, 0);
    let top = put(&mut h, &BLACK, 1);
    for frame in [10, 40] {
        run(
            &mut h,
            T::ToggleKeyframe {
                clips: vec![top],
                param: ParamKind::Opacity,
                frame,
            },
        );
    }
    run(
        &mut h,
        T::SetParam {
            clips: vec![top],
            param: ParamKind::Opacity,
            value: 0.0,
            frame: 40,
        },
    );
    let project = h.current();
    let size = FrameSize::preview(&project.settings, PreviewQuality::Full);
    let frames = render(&project, size, 0, 50);
    let y = |n: usize| luma(&frames[n], size, 320, 180);
    assert_eq!(y(0), 16);
    assert_eq!(y(10), 16);
    assert!((124..=127).contains(&y(25)), "{}", y(25));
    assert_eq!(y(40), 235);
    assert_eq!(y(49), 235);
    assert!((10..40).all(|n| y(n) <= y(n + 1)));
}

/// ฉากที่ใช้ทุกค่า ใช้ทั้ง test ภาพอ้างอิงและ test ที่เทียบกับไฟล์ Export
pub fn scene() -> Arc<Project> {
    let mut h = history(320, 180);
    put(&mut h, &WIDE, 0);
    let top = put(&mut h, &NARROW, 1);
    for (param, value) in [
        (ParamKind::Scale, 60.0),
        (ParamKind::Rotation, 30.0),
        (ParamKind::X, 40.0),
        (ParamKind::Y, -10.0),
        (ParamKind::Opacity, 80.0),
        (ParamKind::CropLeft, 10.0),
        (ParamKind::CropBottom, 20.0),
    ] {
        set(&mut h, top, param, value);
    }
    let logo = put(&mut h, &LOGO, 2);
    set(&mut h, logo, ParamKind::Scale, 30.0);
    set(&mut h, logo, ParamKind::X, -120.0);
    set(&mut h, logo, ParamKind::Y, 50.0);
    h.current()
}

#[test]
fn the_scene_matches_its_golden_image() {
    let project = scene();
    let size = FrameSize::new(320, 180).unwrap();
    let frame = &render(&project, size, 15, 1)[0];
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/m6-scene-320x180.yuv");
    if !golden.is_file() || std::env::var_os("VE_UPDATE_GOLDEN").is_some() {
        std::fs::write(&golden, frame).unwrap();
        println!("wrote {}", golden.display());
    }
    let expected = std::fs::read(&golden).unwrap();
    assert_eq!(frame.len(), expected.len());
    let mut diffs: Vec<u8> = frame
        .iter()
        .zip(&expected)
        .map(|(a, b)| a.abs_diff(*b))
        .collect();
    let mean = diffs.iter().map(|d| f64::from(*d)).sum::<f64>() / diffs.len() as f64;
    diffs.sort_unstable();
    let p99 = diffs[diffs.len() * 99 / 100];
    println!(
        "golden: mean {mean:.3}, 99% within {p99}, worst {}",
        diffs.last().unwrap()
    );
    // การ์ดจอต่างยี่ห้อสุ่มพิกเซลที่ขอบต่างกันเล็กน้อย
    assert!(mean < 1.0 && p99 <= 8, "mean {mean} p99 {p99}");
}

/// ข้อความอยู่ในตัวอ่านเดียวกับภาพ: แก้ขณะหยุดเล่นเห็นทันที และเลื่อนไปที่ใดก็ได้ภาพเดียวกับเล่นต่อเนื่อง
#[test]
fn texts_are_layers_that_redraw_and_animate() {
    use ve_core::text::{Text, TextMotion, TextPatch};
    let mut h = history(640, 360);
    put(&mut h, &WIDE, 0);
    let text = Text {
        content: "ที่ น้ำ ปั้น กู้".into(),
        size: 60.0,
        enter: TextMotion::Type,
        enter_duration: 10,
        exit: TextMotion::Up,
        exit_duration: 10,
        ..Text::default()
    };
    run(
        &mut h,
        T::AddText {
            text: Box::new(text),
            x: 0.0,
            y: 0.0,
            at: 0,
        },
    );
    let project = h.current();
    let mut clips = project.tracks.iter().flat_map(|t| &t.clips);
    let id = clips.rfind(|c| c.text.is_some()).unwrap().id;
    run(
        &mut h,
        T::Trim {
            clip: id,
            edge: ve_core::edit::Edge::End,
            to: 40,
        },
    );
    let size = FrameSize::preview(&h.current().settings, PreviewQuality::Full);
    let played = render(&h.current(), size, 0, 45);
    for at in [0, 4, 9, 20, 33, 39, 40] {
        assert!(
            played[at] == render(&h.current(), size, at as i64, 1)[0],
            "{at}"
        );
    }
    let mut bare = h.current().as_ref().clone();
    for track in &mut bare.tracks {
        track.clips.retain(|c| c.id != id);
    }
    let bare = render(&Arc::new(bare), size, 0, 45);
    let changed = |at: usize| {
        let pairs = played[at].iter().zip(&bare[at]);
        pairs.filter(|(a, b)| a.abs_diff(**b) > 20).count()
    };
    assert!(changed(3) > 0 && changed(3) < changed(6) && changed(6) < changed(20));
    assert_eq!(changed(40), 0, "nothing is left after the clip");

    let mut video = TimelineVideo::new(TOOLS.clone(), h.current(), size, 20);
    video.read_into(&mut Vec::new()).unwrap();
    video.release();
    for patch in [
        TextPatch {
            content: Some("แก้แล้ว".into()),
            ..TextPatch::default()
        },
        TextPatch {
            outline_width: Some(5.0),
            ..TextPatch::default()
        },
        TextPatch {
            exit_duration: Some(30),
            ..TextPatch::default()
        },
    ] {
        let clips = vec![id];
        run(
            &mut h,
            T::SetText {
                clips,
                patch: Box::new(patch),
            },
        );
        let mut redrawn = Vec::new();
        let started = std::time::Instant::now();
        assert!(video.recompose(h.current(), &mut redrawn).unwrap());
        println!(
            "text redraw {:.1} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
        assert!(redrawn == render(&h.current(), size, 20, 1)[0]);
    }
}

#[test]
fn dragging_a_value_redraws_without_decoding_again() {
    let mut h = history(640, 360);
    put(&mut h, &WIDE, 0);
    let top = put(&mut h, &NARROW, 1);
    let size = FrameSize::preview(&h.current().settings, PreviewQuality::Full);
    let mut video = TimelineVideo::new(TOOLS.clone(), h.current(), size, 20);
    video.read_into(&mut Vec::new()).unwrap();
    // ปิด FFmpeg แล้วยังวาดใหม่ได้ (การที่ไฟล์ไม่ถูกล็อกตรวจใน test ของโปรแกรมจริง)
    video.release();
    for value in [10.0, 45.0, 90.0] {
        set(&mut h, top, ParamKind::Rotation, value);
        let mut redrawn = Vec::new();
        let started = std::time::Instant::now();
        assert!(video.recompose(h.current(), &mut redrawn).unwrap());
        println!("redraw {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
        assert!(redrawn == render(&h.current(), size, 20, 1)[0], "{value}");
    }
    // ตัดหัวคลิปทำให้เนื้อหาเปลี่ยน ต้องอ่านไฟล์ใหม่
    run(
        &mut h,
        T::Trim {
            clip: top,
            edge: ve_core::edit::Edge::Start,
            to: 5,
        },
    );
    let mut redrawn = Vec::new();
    assert!(!video.recompose(h.current(), &mut redrawn).unwrap());
    assert!(redrawn.is_empty());
    // หลัง release อ่านเฟรมถัดไปได้ตามปกติ
    let mut next = Vec::new();
    video.read_into(&mut next).unwrap();
    assert!(next == render(&h.current(), size, 21, 1)[0]);
}
