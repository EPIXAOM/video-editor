//! ตัดต่อวิดีโอที่ฝังหมายเลขเฟรม แล้วตรวจว่าได้เฟรมและ sample ที่เลือกพอดี
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::{Arc, LazyLock};
use uuid::Uuid;
use ve_core::edit::Edge;
use ve_core::media::{FrameRate, MediaRef};
use ve_core::timeline::TrackKind;
use ve_core::transition::TransitionKind;
use ve_core::{Command, History, Project, Settings, Ticks, TimelineCommand as T};
use ve_media::decode::{FrameSize, PreviewQuality};
use ve_media::timeline_audio::TimelineAudio;
use ve_media::timeline_video::TimelineVideo;
use ve_media::{FfmpegTools, MediaError, probe, test_pattern};

const FPS30: FrameRate = FrameRate { num: 30, den: 1 };
const NTSC: FrameRate = FrameRate {
    num: 30_000,
    den: 1001,
};
const BLACK: u32 = 0;

static TOOLS: LazyLock<FfmpegTools> =
    LazyLock::new(|| FfmpegTools::locate(None).expect("run scripts/fetch-ffmpeg.ps1 first"));

fn file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name)
}

fn ffmpeg(input: &[&str], source: &Path, output: &[&str], name: &str) -> PathBuf {
    let path = file(name);
    let status = Process::new(&TOOLS.ffmpeg)
        .args(["-v", "error", "-y"])
        .args(input)
        .arg("-i")
        .arg(source)
        .args(output)
        .arg(&path)
        .status();
    assert!(status.unwrap().success(), "{name}");
    path
}

/// 4 วินาที 30 fps มี B-frame และ keyframe ห่าง 2 วินาที
static NUMBERED: LazyLock<PathBuf> = LazyLock::new(|| {
    let path = file("timeline numbered.mp4");
    let encoder = ["-c:v", "mpeg4", "-b:v", "20M", "-bf", "2", "-g", "60"];
    test_pattern::generate(&TOOLS, &path, 4, &encoder).unwrap();
    path
});

fn project(rate: FrameRate, paths: &[&Path]) -> History {
    let settings = Settings {
        width: 1920,
        height: 1080,
        frame_rate: rate,
        sample_rate: 48_000,
    };
    let mut project = Project::new("t".into(), settings).unwrap();
    project.media = paths
        .iter()
        .map(|path| MediaRef {
            id: Uuid::new_v4(),
            path: path.to_path_buf(),
            size_bytes: 0,
            fingerprint: String::new(),
            info: probe::probe(&TOOLS, path).unwrap(),
        })
        .collect();
    let mut history = History::opened(project);
    if paths.is_empty() {
        return history;
    }
    let media = history.current().media.iter().map(|m| m.id).collect();
    run(
        &mut history,
        T::Place {
            media,
            at: None,
            track: None,
            mode: None,
        },
    );
    history
}

fn run(h: &mut History, command: T) {
    h.apply(Command::Timeline(command)).unwrap();
}

fn frames(project: &Arc<Project>, from: i64, count: usize) -> Vec<u32> {
    let size = FrameSize::preview(&project.settings, PreviewQuality::Half);
    let mut video = TimelineVideo::new(TOOLS.clone(), project.clone(), size, from);
    let mut buffer = Vec::new();
    (0..count)
        .map(|_| {
            buffer.clear();
            video.read_into(&mut buffer).unwrap();
            test_pattern::read_index(&buffer, size.width() as usize)
        })
        .collect()
}

fn check_every_start(name: &str, path: &Path, rate: FrameRate, expected: impl Fn(u32) -> u32) {
    let project = project(rate, &[path]).current();
    for from in [0_u32, 1, 2, 29, 31, 59, 60, 61, 88, 116] {
        let wanted: Vec<_> = (from..from + 3).map(&expected).collect();
        assert_eq!(frames(&project, from.into(), 3), wanted, "{name} at {from}");
    }
}

#[test]
fn any_start_gives_the_exact_frame() {
    check_every_start("mp4", &NUMBERED, FPS30, |n| n);
}

#[test]
fn containers_with_coarse_or_fractional_timestamps_are_exact_too() {
    let copy = ["-c", "copy"];
    let mkv = ffmpeg(&[], &NUMBERED, &copy, "timeline.mkv");
    check_every_start("mkv", &mkv, FPS30, |n| n);
    let ntsc = ffmpeg(&["-itsscale", "1.001"], &NUMBERED, &copy, "ntsc.mp4");
    check_every_start("ntsc", &ntsc, NTSC, |n| n);
    let ntsc = ffmpeg(&["-itsscale", "1.001"], &NUMBERED, &copy, "ntsc.mkv");
    check_every_start("ntsc mkv", &ntsc, NTSC, |n| n);
}

#[test]
fn variable_frame_rate_shows_the_frame_on_screen_at_that_time() {
    // ทิ้งเฟรมที่ 3 ของทุก 7 เฟรม ภาพก่อนหน้าจึงต้องค้างอยู่
    let args = [
        "-vf",
        "select='not(eq(mod(n,7),3))'",
        "-fps_mode",
        "vfr",
        "-c:v",
        "mpeg4",
        "-b:v",
        "20M",
    ];
    let vfr = ffmpeg(&[], &NUMBERED, &args, "vfr.mp4");
    let expected = |n| if n % 7 == 3 { n - 1 } else { n };
    check_every_start("vfr", &vfr, FPS30, expected);
}

#[test]
fn cuts_keep_exactly_the_chosen_first_and_last_frame() {
    let mut h = project(FPS30, &[&NUMBERED, &NUMBERED]);
    run(
        &mut h,
        T::Split {
            at: 37,
            clips: vec![],
        },
    );
    run(
        &mut h,
        T::Split {
            at: 71,
            clips: vec![],
        },
    );
    let middle = h.current().tracks[0].clips[1].id;
    run(
        &mut h,
        T::Delete {
            clips: vec![middle],
        },
    );
    let last = h.current().tracks[0].clips[2].id;
    let (edge, to) = (Edge::Start, 120 + 11);
    run(
        &mut h,
        T::Trim {
            clip: last,
            edge,
            to,
        },
    );

    let with_gaps = frames(&h.current(), 35, 38);
    let mut expected = vec![35, 36];
    expected.extend([BLACK; 34]);
    expected.extend([71, 72]);
    assert_eq!(with_gaps, expected);

    run(&mut h, T::CloseGaps);
    // 0..=36 แล้ว 71..=119 แล้ว 11..=119
    let expected: Vec<u32> = (0..37).chain(71..120).chain(11..120).collect();
    assert_eq!(h.current().end(), expected.len() as i64);
    assert_eq!(frames(&h.current(), 0, expected.len()), expected);
}

#[test]
fn picture_shorter_than_sound_holds_the_last_frame() {
    let sound = file("long.wav");
    ffmpeg(
        &["-f", "lavfi"],
        Path::new("sine=r=48000:d=6"),
        &[],
        "long.wav",
    );
    let path = ffmpeg(
        &["-i", NUMBERED.to_str().unwrap()],
        &sound,
        &["-map", "0:v", "-map", "1:a", "-c:v", "copy"],
        "long sound.mp4",
    );
    let project = project(FPS30, &[&path]).current();
    assert_eq!(project.end(), 180);
    assert_eq!(frames(&project, 118, 4), [118, 119, 119, 119]);
    assert_eq!(frames(&project, 170, 3), [119; 3]);
}

fn sound(project: &Arc<Project>, from: i64, samples: usize) -> Vec<f32> {
    let mut audio = TimelineAudio::new(TOOLS.clone(), project.clone(), 48_000, from);
    let mut out = vec![9.0; samples * 2];
    // ขนาดก้อนที่ไม่ลงตัวกับเฟรม เหมือนการเล่นจริง
    for block in out.chunks_mut(1022) {
        audio.read(block).unwrap();
    }
    out
}

/// ค่าของแต่ละ sample บอกเวลาของตัวเอง
fn ramp() -> PathBuf {
    // test รันพร้อมกัน จึงสร้างไฟล์ครั้งเดียว ไม่อย่างนั้นอีก test จะอ่านไฟล์ที่ยังเขียนไม่เสร็จ
    static PATH: LazyLock<PathBuf> = LazyLock::new(|| {
        let source = Path::new("aevalsrc='t/10':s=48000:d=4");
        ffmpeg(&["-f", "lavfi"], source, &["-c:a", "pcm_f32le"], "ramp.wav")
    });
    PATH.clone()
}

#[test]
fn sound_is_cut_at_the_exact_sample() {
    let mut h = project(FPS30, &[&ramp()]);
    run(
        &mut h,
        T::Split {
            at: 31,
            clips: vec![],
        },
    );
    run(
        &mut h,
        T::Split {
            at: 77,
            clips: vec![],
        },
    );
    let middle = h.current().tracks[1].clips[1].id;
    run(
        &mut h,
        T::Delete {
            clips: vec![middle],
        },
    );
    let out = sound(&h.current(), 30, 1600 * 49);
    for (i, pair) in out.chunks(2).enumerate() {
        let frame = 30 + i / 1600;
        let audible = !(31..77).contains(&frame);
        let time = (30 * 1600 + i) as f32 / 48_000.0;
        let expected = if audible { time / 10.0 } else { 0.0 };
        assert!((pair[0] - expected).abs() < 1e-5, "{i}: {pair:?}");
        assert!((pair[0] - pair[1]).abs() < 1e-6);
    }
}

#[test]
fn a_split_without_moving_anything_is_inaudible() {
    let mut h = project(FPS30, &[&NUMBERED]);
    let before = sound(&h.current(), 0, 48_000 * 4);
    for at in [7, 45, 46, 100] {
        run(&mut h, T::Split { at, clips: vec![] });
    }
    assert_eq!(h.current().tracks[1].clips.len(), 5);
    assert!(before == sound(&h.current(), 0, 48_000 * 4));
}

#[test]
fn compressed_sound_starts_where_it_should_after_a_cut() {
    // เสียงดังเฉพาะช่วงวินาทีที่ 2.0-2.1
    let source = "aevalsrc='if(between(t,2,2.1),sin(2*PI*1000*t),0)':s=48000:d=4";
    let lavfi = ["-f", "lavfi"];
    for (name, args) in [
        ("pulse.m4a", ["-c:a", "aac"]),
        ("pulse.mp3", ["-c:a", "mp3_mf"]),
        ("pulse.flac", ["-c:a", "flac"]),
    ] {
        let path = ffmpeg(&lavfi, Path::new(source), &args, name);
        let project = project(FPS30, &[&path]).current();
        let onset = |from: i64| {
            let out = sound(&project, from, 48_000 * 2 + 9600);
            let onset = out.chunks(2).position(|s| s[0].abs() > 0.3).unwrap();
            onset as i64 + from * 1600
        };
        // MP3 ที่ไม่ระบุ encoder delay จะช้าราว 14 ms ในทุกโปรแกรม จึงเทียบกับการเล่นจากต้น
        let reference = onset(0);
        assert!((reference - 96_000).abs() < 800, "{name}: {reference}");
        for from in [45, 59] {
            let error = onset(from) - reference;
            assert!(error.abs() < 100, "{name} from {from}: off by {error}");
        }
    }
}

#[test]
fn a_missing_file_is_reported_once_and_the_rest_still_plays() {
    let gone = ffmpeg(&[], &NUMBERED, &["-c", "copy"], "gone.mp4");
    let project = project(FPS30, &[&gone, &NUMBERED]).current();
    std::fs::remove_file(&gone).unwrap();
    let size = FrameSize::preview(&project.settings, PreviewQuality::Half);
    let mut video = TimelineVideo::new(TOOLS.clone(), project.clone(), size, 117);
    let mut results = Vec::new();
    for _ in 0..4 {
        let mut buffer = Vec::new();
        let result = video.read_into(&mut buffer);
        assert_eq!(buffer.len(), size.yuv420_len());
        results.push((
            matches!(result, Err(MediaError::FileMissing(_))),
            test_pattern::read_index(&buffer, 960),
        ));
    }
    assert_eq!(results, [(true, 0), (false, 0), (false, 0), (false, 0)]);
    let mut audio = TimelineAudio::new(TOOLS.clone(), project, 48_000, 119);
    let mut out = vec![0.0; 1600 * 2];
    assert!(audio.read(&mut out).is_err());
    assert!(audio.read(&mut out).is_ok());
    assert!(out.iter().any(|s| *s != 0.0));
}

#[test]
fn preview_size_follows_the_project_shape() {
    let mut settings = project(FPS30, &[]).current().settings.clone();
    let mut size = |w, h, quality| {
        (settings.width, settings.height) = (w, h);
        let size = FrameSize::preview(&settings, quality);
        (size.width(), size.height())
    };
    use PreviewQuality::{Full, Half, Quarter};
    assert_eq!(size(1920, 1080, Half), (960, 540));
    assert_eq!(size(1080, 1920, Half), (540, 960));
    assert_eq!(size(640, 360, Half), (640, 360));
    assert_eq!(size(3840, 2160, Full), (1920, 1080));
    assert_eq!(size(3840, 2160, Quarter), (480, 270));
}

#[test]
fn track_volume_mute_and_solo_change_the_mix() {
    let ramp = ramp();
    let mut h = project(FPS30, &[&ramp]);
    run(
        &mut h,
        T::AddTrack {
            kind: TrackKind::Audio,
        },
    );
    let second = h.current().tracks[2].id;
    let media = vec![h.current().media[0].id];
    let place = T::Place {
        media,
        at: Some(0),
        track: Some(second),
        mode: None,
    };
    run(&mut h, place);
    let first = h.current().tracks[1].id;
    let set = |track, muted, solo, gain_db| T::SetTrack {
        track,
        locked: None,
        hidden: None,
        muted: Some(muted),
        solo: Some(solo),
        gain_db: Some(gain_db),
    };
    // ค่า sample ที่ 1 วินาทีของไฟล์คือ 0.1
    let level = |h: &History| sound(&h.current(), 30, 1)[0];
    assert!((level(&h) - 0.2).abs() < 1e-5);
    run(&mut h, set(second, false, false, -6.0));
    assert!((level(&h) - (0.1 + 0.1 * 10f32.powf(-0.3))).abs() < 1e-5);
    run(&mut h, set(first, true, false, 0.0));
    assert!((level(&h) - 0.1 * 10f32.powf(-0.3)).abs() < 1e-5);
    // Solo ชนะ Mute ของ track อื่น แต่ track ที่ Mute ไว้ยังเงียบแม้เปิด Solo
    run(&mut h, set(first, false, true, 0.0));
    assert!((level(&h) - 0.1).abs() < 1e-5);
    run(&mut h, set(first, true, true, 0.0));
    assert!(level(&h).abs() < 1e-6);
}

#[test]
fn freeze_frame_png_is_the_frame_the_monitor_shows() {
    let mut history = project(FPS30, &[&NUMBERED]);
    // เริ่มคลิปที่วินาทีที่ 1 ของไฟล์ ภาพนิ่งต้องตามตำแหน่งในไฟล์ ไม่ใช่ตำแหน่งบน Timeline
    let clip = history.current().tracks[0].clips[0].id;
    run(
        &mut history,
        T::Trim {
            clip,
            edge: Edge::Start,
            to: 30,
        },
    );
    run(&mut history, T::CloseGaps);
    let project = history.current();
    let size = FrameSize::preview(&project.settings, PreviewQuality::Half);
    for frame in [0, 1, 29, 47, 89] {
        let png = file(&format!("freeze {frame}.png"));
        ve_media::still::save_png(&TOOLS, project.clone(), frame, &png).unwrap();
        assert_eq!(
            probe::probe(&TOOLS, &png).unwrap().kind,
            ve_core::media::MediaKind::Image
        );
        let back = ve_media::decode::extract_frame(&TOOLS, &png, 0.0, size).unwrap();
        let shown = frames(&project, frame, 1)[0];
        assert_eq!(
            test_pattern::read_index(&back, size.width() as usize),
            shown,
            "at {frame}"
        );
        assert_eq!(shown, u32::try_from(frame).unwrap() + 30);
    }
}

#[test]
fn faster_and_slower_clips_show_the_right_frames() {
    let mut h = project(FPS30, &[&NUMBERED]);
    let clip = h.current().tracks[0].clips[0].id;
    run(
        &mut h,
        T::SetSpeed {
            clips: vec![clip],
            speed: 200,
        },
    );
    let project = h.current();
    assert_eq!(project.end(), 60);
    assert_eq!(frames(&project, 0, 4), [0, 2, 4, 6]);
    assert_eq!(frames(&project, 31, 3), [62, 64, 66]);
    // ตัดแบ่งแล้วทำส่วนหลังให้ช้าลงครึ่งหนึ่ง
    run(
        &mut h,
        T::Split {
            at: 20,
            clips: vec![],
        },
    );
    let rest = h.current().tracks[0].clips[1].id;
    run(
        &mut h,
        T::SetSpeed {
            clips: vec![rest],
            speed: 50,
        },
    );
    let project = h.current();
    assert_eq!(frames(&project, 18, 6), [36, 38, 40, 40, 41, 41]);
}

#[test]
fn sound_follows_the_clip_speed() {
    let mut h = project(FPS30, &[&ramp()]);
    let clip = h.current().tracks[1].clips[0].id;
    run(
        &mut h,
        T::SetSpeed {
            clips: vec![clip],
            speed: 200,
        },
    );
    let project = h.current();
    assert_eq!(project.end(), 60);
    let out = sound(&project, 0, 96_000);
    // ค่าของ sample บอกเวลาในไฟล์ เร็วขึ้นสองเท่าจึงเป็นสองเท่าของเวลาบน Timeline
    for second in [0.25_f64, 0.75, 1.5, 1.9] {
        let at = (second * 48_000.0) as usize * 2;
        let window = &out[at - 960..at + 960];
        let mean = window.iter().sum::<f32>() / window.len() as f32;
        let wanted = (second * 2.0 / 10.0) as f32;
        assert!(
            (mean - wanted).abs() < 0.01,
            "at {second}s: {mean} not {wanted}"
        );
    }
}

/// เสียงคงที่ 0.5 ทั้งไฟล์
fn steady() -> PathBuf {
    // test รันพร้อมกัน จึงสร้างไฟล์ครั้งเดียว ไม่อย่างนั้นอีก test จะอ่านไฟล์ที่ยังเขียนไม่เสร็จ
    static PATH: LazyLock<PathBuf> = LazyLock::new(|| {
        let source = Path::new("aevalsrc='0.5':s=48000:d=4");
        ffmpeg(
            &["-f", "lavfi"],
            source,
            &["-c:a", "pcm_f32le"],
            "steady.wav",
        )
    });
    PATH.clone()
}

#[test]
fn crossfades_and_fades_follow_their_curve() {
    let mut h = project(FPS30, &[&steady(), &ramp()]);
    let ids: Vec<_> = h.current().tracks[1].clips.iter().map(|c| c.id).collect();
    // ตัดหัวคลิปที่สองออก เพื่อให้มีเสียงก่อนจุดตัดเหลือให้ผสม
    run(
        &mut h,
        T::Split {
            at: 150,
            clips: vec![],
        },
    );
    let head = h.current().tracks[1].clips[1].id;
    run(&mut h, T::RippleDelete { clips: vec![head] });
    let second = h.current().tracks[1].clips[1].clone();
    assert_eq!((second.start, second.source_in.0), (120, Ticks::PER_SECOND));
    let set = |clip, edge, kind, duration| T::SetTransition {
        clips: vec![clip],
        edge,
        kind,
        duration: Some(duration),
    };
    run(
        &mut h,
        set(second.id, Edge::Start, TransitionKind::CrossDissolve, 30),
    );
    run(&mut h, set(ids[0], Edge::Start, TransitionKind::FadeIn, 15));
    run(
        &mut h,
        set(second.id, Edge::End, TransitionKind::FadeOut, 15),
    );
    let end = h.current().end();
    let out = sound(&h.current(), 0, 1600 * end as usize);
    let quarter = std::f32::consts::FRAC_PI_2;
    for (i, pair) in out.chunks(2).enumerate().step_by(7) {
        let frame = i as f32 / 1600.0;
        // คลิปที่สองเล่นไฟล์ที่ไล่ค่าตามเวลา โดยเฟรม 120 คือวินาทีที่ 1
        let ramp = (frame - 90.0) / 300.0;
        let p = |a: f32, b: f32| ((frame - a) / (b - a)).clamp(0.0, 1.0) * quarter;
        let first = 0.5 * p(0.0, 15.0).sin() * p(105.0, 135.0).cos();
        let second = ramp * p(105.0, 135.0).sin() * p(end as f32 - 15.0, end as f32).cos();
        let first = if frame < 120.0 { first } else { 0.0 };
        // ไฟล์แรกหมดที่เฟรม 120 หลังจากนั้นเหลือแต่คลิปที่สอง
        let expected = first + if frame >= 105.0 { second } else { 0.0 };
        assert!(
            (pair[0] - expected).abs() < 1e-3,
            "{frame}: {} not {expected}",
            pair[0]
        );
    }
}

#[test]
fn a_crossfade_between_two_halves_of_one_clip_changes_nothing() {
    let mut h = project(FPS30, &[&NUMBERED]);
    let before = sound(&h.current(), 0, 48_000 * 4);
    run(
        &mut h,
        T::Split {
            at: 60,
            clips: vec![],
        },
    );
    let second = h.current().tracks[1].clips[1].id;
    run(
        &mut h,
        T::SetTransition {
            clips: vec![second],
            edge: Edge::Start,
            kind: TransitionKind::CrossDissolve,
            duration: None,
        },
    );
    assert!(before == sound(&h.current(), 0, 48_000 * 4));
}

#[test]
fn clip_volume_follows_its_keyframes_smoothly() {
    let mut h = project(FPS30, &[&steady()]);
    let clip = h.current().tracks[1].clips[0].id;
    let set = |value, frame| T::SetVolume {
        clips: vec![clip],
        value,
        frame,
    };
    run(&mut h, set(-6.0, 0));
    let out = sound(&h.current(), 0, 100);
    assert!((out[0] - 0.5 * 0.501_187).abs() < 1e-5);
    run(
        &mut h,
        T::ToggleVolumeKeyframe {
            clips: vec![clip],
            frame: 30,
        },
    );
    run(&mut h, set(-26.0, 50));
    let out = sound(&h.current(), 20, 1600 * 40);
    for (i, pair) in out.chunks(2).enumerate() {
        let frame = 20.0 + i as f32 / 1600.0;
        let db = -6.0 - (frame - 30.0).clamp(0.0, 20.0);
        let expected = 0.5 * 10f32.powf(db / 20.0);
        assert!(
            (pair[0] - expected).abs() < 0.0005,
            "{frame}: {} not {expected}",
            pair[0]
        );
    }
}

/// ภาพหนึ่งแทร็กกับเสียงสามแทร็กที่ค่าต่างกัน เหมือนไฟล์จากโปรแกรมอัดจอ
fn recording() -> PathBuf {
    let path = file("three sounds.mkv");
    let tone = |value: &str, layout: &str| format!("aevalsrc='{value}':s=48000:d=2:c={layout}");
    let mut cmd = Process::new(&TOOLS.ffmpeg);
    cmd.args(["-v", "error", "-y", "-f", "lavfi", "-i"]);
    cmd.arg("color=red:s=64x64:r=30:d=2");
    for source in [
        tone("0.1|0.1", "stereo"),
        tone("0.2", "mono"),
        tone("0.3|0.3", "stereo"),
    ] {
        cmd.args(["-f", "lavfi", "-i", &source]);
    }
    cmd.args([
        "-map",
        "0",
        "-map",
        "1",
        "-map",
        "2",
        "-map",
        "3",
        "-c:v",
        "mpeg4",
        "-c:a",
        "pcm_f32le",
    ]);
    cmd.args(["-metadata:s:a:1", "title=ไมค์"]).arg(&path);
    assert!(cmd.status().unwrap().success());
    path
}

#[test]
fn every_sound_of_a_file_plays_from_its_own_track() {
    use ve_core::timeline::TrackKind::Audio;
    let path = recording();
    let mut h = project(FPS30, &[]);
    let mut media = MediaRef {
        id: Uuid::new_v4(),
        path: path.clone(),
        size_bytes: 0,
        fingerprint: "three".into(),
        info: probe::probe(&TOOLS, &path).unwrap(),
    };
    let titles: Vec<_> = media.info.sounds().map(|s| s.title.as_deref()).collect();
    assert_eq!(titles, [None, Some("ไมค์"), None]);

    // โปรเจกต์จากเวอร์ชันก่อนรู้จักแทร็กเดียว อ่านที่เหลือเพิ่มตอนเปิด
    let complete = media.clone();
    media.info.more_audio = None;
    ve_media::import::find_sounds(&TOOLS, std::slice::from_mut(&mut media));
    assert_eq!(media, complete);

    let dir = file("three sounds cache");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (sound, level) in [(0, 0.1), (1, 0.2), (2, 0.3)] {
        let peaks = ve_media::waveform::load_or_create(&TOOLS, &media, sound, &dir).unwrap();
        let expected = (level * 255.0_f32).round() as u8;
        assert!(peaks[5..190].iter().all(|p| *p == expected), "{sound}");
    }

    let id = media.id;
    h.apply(Command::AddMedia(vec![media])).unwrap();
    let place = |h: &mut History| {
        run(
            h,
            T::Place {
                media: vec![id],
                at: Some(0),
                track: None,
                mode: None,
            },
        )
    };
    let level = |h: &History| sound(&h.current(), 0, 48_000)[40_000];
    place(&mut h);
    assert!((level(&h) - 0.1).abs() < 1e-4, "one track waits");
    h.undo();
    run(&mut h, T::AddTrack { kind: Audio });
    run(&mut h, T::AddTrack { kind: Audio });
    place(&mut h);
    assert!((level(&h) - 0.6).abs() < 1e-4, "{}", level(&h));
    let picture = h.current().tracks[0].clips[0].id;
    for (wanted, expected) in [(vec![1], 0.2), (vec![0, 2], 0.4)] {
        run(
            &mut h,
            T::SetSounds {
                clip: picture,
                sounds: wanted,
            },
        );
        assert!((level(&h) - expected).abs() < 1e-4, "{}", level(&h));
    }
}
