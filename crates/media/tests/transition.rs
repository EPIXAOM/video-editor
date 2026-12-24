//! Transition ด้วยไฟล์จริง: ใช้เนื้อหานอกขอบคลิป ค้างภาพเมื่อไม่พอ และเลื่อนไปที่ใดก็ได้ภาพเดียวกับเล่นต่อเนื่อง
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::{Arc, LazyLock};
use uuid::Uuid;
use ve_core::edit::Edge;
use ve_core::media::{FrameRate, MediaRef};
use ve_core::timeline::{Clip, TrackKind};
use ve_core::transition::TransitionKind;
use ve_core::{Command, History, Project, Settings, TimelineCommand as T};
use ve_media::decode::{FrameSize, PreviewQuality};
use ve_media::timeline_video::TimelineVideo;
use ve_media::{FfmpegTools, probe};

const FPS30: FrameRate = FrameRate { num: 30, den: 1 };
const LUMA: usize = 320 * 180;

static TOOLS: LazyLock<FfmpegTools> =
    LazyLock::new(|| FfmpegTools::locate(None).expect("run scripts/fetch-ffmpeg.ps1 first"));

fn generate(graph: &str, name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let status = Process::new(&TOOLS.ffmpeg)
        .args([
            "-v", "error", "-y", "-f", "lavfi", "-i", graph, "-c:v", "ffv1",
        ])
        .arg(&path)
        .status();
    assert!(status.unwrap().success(), "{name}");
    path
}

static A: LazyLock<PathBuf> = LazyLock::new(|| generate("testsrc2=s=320x180:r=30:d=2", "tr a.mkv"));
static B: LazyLock<PathBuf> = LazyLock::new(|| generate("testsrc=s=320x180:r=30:d=2", "tr b.mkv"));

fn run(h: &mut History, command: T) {
    h.apply(Command::Timeline(command)).unwrap();
}

fn two(first: &Path, second: &Path) -> History {
    let settings = Settings {
        width: 320,
        height: 180,
        frame_rate: FPS30,
        sample_rate: 48_000,
    };
    let mut h = History::opened(Project::new("t".into(), settings).unwrap());
    for path in [first, second] {
        let media = MediaRef {
            id: Uuid::new_v4(),
            path: path.to_path_buf(),
            size_bytes: 0,
            fingerprint: String::new(),
            info: probe::probe(&TOOLS, path).unwrap(),
        };
        let id = media.id;
        h.apply(Command::AddMedia(vec![media])).unwrap();
        let place = T::Place {
            media: vec![id],
            at: None,
            track: None,
            mode: None,
        };
        run(&mut h, place);
    }
    h
}

fn clips(h: &History) -> Vec<Clip> {
    let project = h.current();
    project
        .tracks
        .iter()
        .find(|t| t.kind == TrackKind::Visual)
        .unwrap()
        .clips
        .clone()
}

fn video(project: Arc<Project>, at: i64) -> TimelineVideo {
    let size = FrameSize::preview(&project.settings, PreviewQuality::Full);
    TimelineVideo::new(TOOLS.clone(), project, size, at)
}

fn frame(project: &Arc<Project>, at: i64) -> Vec<u8> {
    let mut out = Vec::new();
    video(project.clone(), at).read_into(&mut out).unwrap();
    out
}

fn difference(a: &[u8], b: &[u8]) -> f64 {
    let sum: f64 = a
        .iter()
        .zip(b)
        .map(|(a, b)| f64::from(a.abs_diff(*b)))
        .sum();
    sum / a.len() as f64
}

#[test]
fn a_dissolve_uses_the_hidden_content_of_both_clips() {
    let mut h = two(&A, &B);
    let plain = h.current();
    let ids: Vec<Uuid> = clips(&h).iter().map(|c| c.id).collect();
    // A ใช้ 0..40 เหลือ 20 เฟรม, B เริ่มที่เฟรม 15
    run(
        &mut h,
        T::RippleTrim {
            clip: ids[0],
            edge: Edge::End,
            to: 40,
        },
    );
    run(
        &mut h,
        T::RippleTrim {
            clip: ids[1],
            edge: Edge::Start,
            to: 55,
        },
    );
    run(
        &mut h,
        T::SetTransition {
            clips: vec![ids[0]],
            edge: Edge::End,
            kind: TransitionKind::CrossDissolve,
            duration: Some(20),
        },
    );
    let project = h.current();
    let view = &project.transition_views()[0];
    assert_eq!(
        (view.start, view.end, view.held_before, view.held_after),
        (30, 50, 0, 0)
    );
    let mut playing = video(project.clone(), 25);
    for at in 25..55 {
        let mut got = Vec::new();
        playing.read_into(&mut got).unwrap();
        // เลื่อนมาที่เฟรมนี้โดยตรงต้องได้ภาพเดียวกับเล่นต่อเนื่อง
        if at % 4 == 0 {
            assert!(difference(&got, &frame(&project, at)) < 0.01, "seek {at}");
        }
        if at % 5 == 0 {
            let p = if at < 30 {
                0.0
            } else if at >= 50 {
                1.0
            } else {
                (at - 29) as f64 / 21.0
            };
            let a = frame(&plain, at.min(59));
            let b = frame(&plain, 60 + at - 25);
            let want: Vec<u8> = a
                .iter()
                .zip(&b)
                .map(|(a, b)| (f64::from(*a) * (1.0 - p) + f64::from(*b) * p).round() as u8)
                .collect();
            let d = difference(&got[..LUMA], &want[..LUMA]);
            assert!(d < 1.0, "frame {at}: {d}");
        }
    }
}

#[test]
fn missing_content_is_held_at_both_sides() {
    let mut h = two(&A, &B);
    let plain = h.current();
    let ids: Vec<Uuid> = clips(&h).iter().map(|c| c.id).collect();
    run(
        &mut h,
        T::SetTransition {
            clips: vec![ids[1]],
            edge: Edge::Start,
            kind: TransitionKind::Slide,
            duration: Some(20),
        },
    );
    let set = |key: &str, value| T::SetTransitionParam {
        clip: ids[1],
        edge: Edge::Start,
        key: key.into(),
        value,
    };
    run(&mut h, set("motion", 1.0));
    let project = h.current();
    let mut playing = video(project.clone(), 45);
    let (last_a, first_b) = (frame(&plain, 59), frame(&plain, 60));
    for at in 45..75 {
        let mut got = Vec::new();
        playing.read_into(&mut got).unwrap();
        if [52, 60, 66, 69, 70].contains(&at) {
            assert!(difference(&got, &frame(&project, at)) < 0.01, "seek {at}");
        }
        if (50..70).contains(&at) {
            // B เลื่อนเข้ามาจากซ้าย: ซ้ายสุดของจอคือส่วนขวาของ B
            let moved = ((at - 49) as f64 / 21.0 * 320.0).round() as usize;
            let (a, b) = (frame(&plain, at.min(59)), frame(&plain, at.max(60)));
            if at < 60 {
                assert_eq!(b, first_b)
            } else {
                assert_eq!(a, last_a)
            }
            let row = 90 * 320;
            let want: Vec<u8> = b[row + 320 - moved..row + 320]
                .iter()
                .chain(&a[row..row + 320 - moved])
                .copied()
                .collect();
            let d = difference(&got[row..row + 320], &want);
            assert!(d < 1.5, "frame {at}: {d}");
        }
    }
}

#[test]
fn every_kind_changes_the_picture_and_recompose_follows_its_values() {
    let mut h = two(&A, &B);
    let plain = h.current();
    let ids: Vec<Uuid> = clips(&h).iter().map(|c| c.id).collect();
    for kind in TransitionKind::ALL {
        let mut h = History::opened((*plain).clone());
        run(
            &mut h,
            T::SetTransition {
                clips: vec![ids[1]],
                edge: Edge::Start,
                kind,
                duration: Some(16),
            },
        );
        let project = h.current();
        let view = project.transition_views().remove(0);
        for at in [view.start - 1, view.end] {
            assert_eq!(
                frame(&project, at),
                frame(&plain, at),
                "{kind:?} outside at {at}"
            );
        }
        let middle = (view.start + view.end) / 2;
        let d = difference(&frame(&project, middle), &frame(&plain, middle));
        println!("{kind:?}: {d:.1}");
        assert!(d > 2.0, "{kind:?} {d}");
    }
    run(
        &mut h,
        T::SetTransition {
            clips: vec![ids[1]],
            edge: Edge::Start,
            kind: TransitionKind::Wipe,
            duration: Some(16),
        },
    );
    let mut still = video(h.current(), 58);
    still.read_into(&mut Vec::new()).unwrap();
    still.release();
    run(
        &mut h,
        T::SetTransitionParam {
            clip: ids[1],
            edge: Edge::Start,
            key: "direction".into(),
            value: 2.0,
        },
    );
    let mut out = Vec::new();
    assert!(still.recompose(h.current(), &mut out).unwrap());
    assert_eq!(out, frame(&h.current(), 58));
    // เอา Transition ออกแล้วเหลือคลิปเดียวที่เห็น ต้องอ่านใหม่
    run(
        &mut h,
        T::RemoveTransition {
            clip: ids[1],
            edge: Edge::Start,
        },
    );
    assert!(!still.recompose(h.current(), &mut out).unwrap());
}
