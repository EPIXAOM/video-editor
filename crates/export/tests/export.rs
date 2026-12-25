//! ส่งออกจริงแล้วอ่านไฟล์ผลลัพธ์กลับมาเทียบกับ Timeline
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use uuid::Uuid;
use ve_core::audio::{Filter, FilterKind};
use ve_core::edit::Edge;
use ve_core::export::{AudioCodec, Container, EncoderBackend, ExportOptions, builtin_presets};
use ve_core::media::{FrameRate, MediaRef};
use ve_core::transition::TransitionKind;
use ve_core::{Command, History, Project, Settings, TimelineCommand as T};
use ve_export::{
    ExportError, ExportRange, ExportSettings, Finished, Phase, Progress, export, output_frames,
    plan, source_frame,
};
use ve_media::decode::{FrameSize, FrameStream};
use ve_media::encoders::{self, Codec};
use ve_media::{FfmpegTools, probe, test_pattern};

const FPS30: FrameRate = FrameRate { num: 30, den: 1 };

static TOOLS: LazyLock<FfmpegTools> =
    LazyLock::new(|| FfmpegTools::locate(None).expect("run scripts/fetch-ffmpeg.ps1 first"));

/// โฟลเดอร์ว่างของ test แต่ละตัว ใช้ตรวจว่าไม่มีไฟล์ค้าง
fn folder(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("ส่งออก {name}"));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn files(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).unwrap();
    let mut names: Vec<_> = entries
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn ffmpeg(args: &[&str], output: &Path) {
    let mut cmd = Process::new(&TOOLS.ffmpeg);
    cmd.args(["-v", "error", "-y"]).args(args).arg(output);
    assert!(cmd.status().unwrap().success(), "{output:?}");
}

/// วิดีโอ 1080p ที่ฝังหมายเลขเฟรม
fn numbered(folder: &Path, seconds: u32) -> PathBuf {
    let path = folder.join("numbered.mp4");
    let encoder = ["-c:v", "mpeg4", "-b:v", "20M", "-bf", "2", "-g", "60"];
    test_pattern::generate(&TOOLS, &path, seconds, &encoder).unwrap();
    path
}

fn history(rate: FrameRate, paths: &[&Path]) -> History {
    let settings = Settings {
        width: 1920,
        height: 1080,
        frame_rate: rate,
        sample_rate: 48_000,
    };
    let mut project = Project::new("t".into(), settings).unwrap();
    let media = paths.iter().map(|path| MediaRef {
        id: Uuid::new_v4(),
        path: path.to_path_buf(),
        size_bytes: 0,
        fingerprint: String::new(),
        info: probe::probe(&TOOLS, path).unwrap(),
    });
    project.media = media.collect();
    let mut history = History::opened(project);
    if !paths.is_empty() {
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
    }
    history
}

fn run(h: &mut History, command: T) {
    h.apply(Command::Timeline(command)).unwrap();
}

fn settings(output: PathBuf, encoder: &str) -> ExportSettings {
    ExportSettings {
        output,
        encoder: encoder.into(),
        range: None,
        options: ExportOptions {
            codec: encoders::find(encoder).map_or(Codec::H264, |(codec, _)| codec),
            short_side: Some(720),
            ..ExportOptions::default()
        },
    }
}

fn go(project: &Arc<Project>, settings: &ExportSettings) -> Result<Finished, ExportError> {
    export(&TOOLS, project, settings, &AtomicBool::new(false), |_| {})
}

/// หมายเลขของทุกเฟรมในไฟล์ผลลัพธ์
fn indexes(path: &Path, rate: FrameRate) -> Vec<u32> {
    let size = FrameSize::new(1280, 720).unwrap();
    let mut stream = FrameStream::open(&TOOLS, path, size, rate).unwrap();
    let mut buffer = Vec::new();
    let mut found = Vec::new();
    while stream.read_into(&mut buffer).unwrap() {
        found.push(test_pattern::read_index(&buffer, 1280));
        buffer.clear();
    }
    found
}

static ENCODERS: LazyLock<Vec<encoders::EncoderStatus>> =
    LazyLock::new(|| encoders::check_all(&TOOLS));

fn usable(codecs: &[Codec]) -> Vec<&'static str> {
    let all = ENCODERS.iter();
    all.filter(|e| e.usable && codecs.contains(&e.codec))
        .map(|e| e.name)
        .collect()
}

/// ทุก encoder ที่เครื่องนี้มี ต้องให้เฟรมครบ ตรงลำดับ และตรงจุดตัด
#[test]
fn every_encoder_keeps_the_exact_frames() {
    let dir = folder("encoders");
    let source = numbered(&dir, 4);
    let mut h = history(FPS30, &[&source]);
    for at in [37, 71] {
        run(&mut h, T::Split { at, clips: vec![] });
    }
    let middle = h.current().tracks[0].clips[1].id;
    run(
        &mut h,
        T::Delete {
            clips: vec![middle],
        },
    );
    run(&mut h, T::CloseGaps);
    let project = h.current();
    let expected: Vec<u32> = (0..37).chain(71..120).collect();
    assert_eq!(project.end(), 86);

    let encoders = usable(&[Codec::H264, Codec::H265, Codec::Av1]);
    assert!(encoders.contains(&"libopenh264"), "{encoders:?}");
    assert!(encoders.contains(&"libkvazaar"), "{encoders:?}");
    assert!(encoders.contains(&"libsvtav1"), "{encoders:?}");
    for encoder in encoders {
        let output = dir.join(format!("{encoder}.mp4"));
        let finished = go(&project, &settings(output.clone(), encoder)).unwrap();
        assert_eq!(finished.frames, 86);
        assert_eq!(indexes(&output, FPS30), expected, "{encoder}");
        println!(
            "{encoder}: {} bytes, {:.1}s",
            finished.bytes, finished.seconds
        );
    }
    assert!(!files(&dir).iter().any(|f| f.contains("partial")));
}

/// คลิปต่างขนาด ต่าง frame rate ต่างชนิด รวมเป็นไฟล์เดียว
#[test]
fn different_sources_become_one_file() {
    let dir = folder("mixed");
    let make = |name: &str, args: &[&str]| {
        let path = dir.join(name);
        ffmpeg(args, &path);
        path
    };
    let video = numbered(&dir, 2);
    let small = make(
        "small.mkv",
        &[
            "-f",
            "lavfi",
            "-i",
            "color=red:s=640x480:r=25",
            "-f",
            "lavfi",
            "-i",
            "sine=1000:r=44100",
            "-t",
            "2",
            "-c:v",
            "mpeg4",
            "-q:v",
            "2",
            "-c:a",
            "flac",
        ],
    );
    let tall = make(
        "tall.webm",
        &[
            "-f",
            "lavfi",
            "-i",
            "color=lime:s=360x640:r=24000/1001",
            "-t",
            "2",
            "-c:v",
            "libvpx-vp9",
        ],
    );
    let still = make(
        "still.png",
        &[
            "-f",
            "lavfi",
            "-i",
            "color=blue:s=300x300",
            "-frames:v",
            "1",
        ],
    );
    for rate in [
        FPS30,
        FrameRate {
            num: 30_000,
            den: 1001,
        },
    ] {
        let project = history(rate, &[&video, &small, &tall, &still]).current();
        let output = dir.join("ผลลัพธ์ รวม.mp4");
        // go() ตรวจจำนวนเฟรม ความยาว และเสียงด้วย ffprobe ก่อนคืน Ok
        let finished = go(&project, &settings(output.clone(), "libopenh264")).unwrap();
        assert_eq!(finished.frames, project.end());

        let info = probe::probe(&TOOLS, &output).unwrap();
        assert!(info.video.is_some() && info.audio.is_some());
        let clips = &project.tracks[0].clips;
        // (Y, Cb, Cr) กลางภาพ และมุมซ้ายบนซึ่งต้องเป็นขอบดำเมื่อสัดส่วนไม่ตรง
        for (clip, colour) in clips[1..]
            .iter()
            .zip([(63, 102, 240), (173, 42, 26), (32, 240, 118)])
        {
            let (centre, corner) = pixels(&output, rate, clip.start + 10);
            assert!(near(centre, colour), "{centre:?} should be {colour:?}");
            assert!(near(corner, (16, 128, 128)), "{corner:?} should be black");
        }
    }
    assert!(!files(&dir).iter().any(|f| f.contains("partial")));
}

fn pixels(path: &Path, rate: FrameRate, frame: i64) -> ([u8; 3], [u8; 3]) {
    let size = FrameSize::new(1280, 720).unwrap();
    let mut stream = FrameStream::at(&TOOLS, path, rate.ticks(frame), size, rate).unwrap();
    let mut b = Vec::new();
    assert!(stream.read_into(&mut b).unwrap());
    let luma = 1280 * 720;
    let at = |x: usize, y: usize| {
        let c = luma + y / 2 * 640 + x / 2;
        [b[y * 1280 + x], b[c], b[c + luma / 4]]
    };
    (at(640, 360), at(8, 8))
}

fn near(got: [u8; 3], want: (u8, u8, u8)) -> bool {
    let want = [want.0, want.1, want.2];
    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 8)
}

/// เงียบ 1 วินาที แล้วมีเสียงพร้อมภาพขาว
fn beep(dir: &Path) -> PathBuf {
    let source = dir.join("beep.mkv");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "color=black:s=640x360:r=30,drawbox=t=fill:c=white:enable='gte(t,1)'",
            "-f",
            "lavfi",
            "-i",
            "aevalsrc='if(gte(t,1),0.5*sin(2*PI*1000*t),0)':s=48000",
            "-t",
            "2",
            "-c:v",
            "mpeg4",
            "-q:v",
            "2",
            "-c:a",
            "pcm_s16le",
        ],
        &source,
    );
    source
}

/// เสียงในไฟล์ต้องเริ่มตรงกับภาพ ไม่ช้าเพราะ AAC
#[test]
fn sound_starts_with_its_picture() {
    let dir = folder("sync");
    let source = beep(&dir);
    let project = history(FPS30, &[&source]).current();
    let output = dir.join("out.mp4");
    go(&project, &settings(output.clone(), "libopenh264")).unwrap();

    let decoded = Process::new(&TOOLS.ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(&output)
        .args(["-map", "0:a", "-ac", "1", "-f", "s16le", "-"])
        .output()
        .unwrap();
    let samples = decoded
        .stdout
        .chunks(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]));
    let first = samples
        .into_iter()
        .position(|s| s.unsigned_abs() > 4000)
        .unwrap();
    let late = (first as f64 - 48_000.0) / 48.0;
    assert!(late.abs() < 3.0, "sound is {late:.1} ms after the picture");

    let bright = |frame| pixels(&output, FPS30, frame).0[0] > 200;
    assert!(!bright(29) && bright(30));
}

/// ยกเลิกระหว่างเข้ารหัสภาพ: ไม่มีไฟล์ค้าง และไฟล์เดิมไม่ถูกแตะ
#[test]
fn cancelling_leaves_nothing_behind() {
    let dir = folder("cancel");
    let source = numbered(&dir, 4);
    let project = history(FPS30, &[&source]).current();
    let output = dir.join("old.mp4");
    std::fs::write(&output, "existing work").unwrap();
    let cancel = AtomicBool::new(false);
    let mut seen: Vec<Progress> = Vec::new();
    let result = export(
        &TOOLS,
        &project,
        &settings(output.clone(), "libopenh264"),
        &cancel,
        |p| {
            if p.phase == Phase::Video {
                cancel.store(true, Ordering::Relaxed);
            }
            seen.push(p);
        },
    );
    assert!(matches!(result, Err(ExportError::Cancelled)), "{result:?}");
    assert_eq!(files(&dir), ["numbered.mp4", "old.mp4"]);
    assert_eq!(std::fs::read(&output).unwrap(), b"existing work");
    assert!(seen.iter().all(|p| p.phase != Phase::Verifying));
}

#[test]
fn progress_only_moves_forward_and_reaches_the_end() {
    let dir = folder("progress");
    let source = numbered(&dir, 4);
    let project = history(FPS30, &[&source]).current();
    let mut seen = Vec::new();
    let output = dir.join("out.mp4");
    let settings = settings(output.clone(), "libopenh264");
    let never = AtomicBool::new(false);
    let finished = export(&TOOLS, &project, &settings, &never, |p| seen.push(p)).unwrap();
    let frames: Vec<_> = seen.iter().map(|p| p.frame).collect();
    assert!(frames.is_sorted(), "{frames:?}");
    let last_video = seen.iter().rfind(|p| p.phase == Phase::Video).unwrap();
    assert_eq!(last_video.frame, 120);
    assert_eq!(last_video.seconds_left, Some(0.0));
    assert_eq!(finished.bytes, std::fs::metadata(&output).unwrap().len());
    assert_eq!(seen.last().unwrap().phase, Phase::Verifying);
}

#[test]
fn each_problem_has_its_own_error() {
    let dir = folder("errors");
    let source = numbered(&dir, 1);
    let project = history(FPS30, &[&source]).current();
    let out = |name: &str| settings(dir.join(name), "libopenh264");

    let empty = history(FPS30, &[]).current();
    let result = go(&empty, &out("a.mp4"));
    assert!(matches!(result, Err(ExportError::EmptyTimeline)));

    let result = go(&project, &out("NUMBERED.mp4"));
    assert!(matches!(result, Err(ExportError::OverwritesSource(_))));

    let result = go(&project, &out("no such folder/a.mp4"));
    assert!(matches!(result, Err(ExportError::NotWritable { .. })));

    // ไฟล์เดิมที่ห้ามเขียนต้องรู้ก่อนเริ่ม
    let locked = dir.join("locked.mp4");
    std::fs::write(&locked, "x").unwrap();
    let mut permissions = std::fs::metadata(&locked).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&locked, permissions.clone()).unwrap();
    let result = go(&project, &out("locked.mp4"));
    assert!(matches!(result, Err(ExportError::NotWritable { .. })));
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    std::fs::set_permissions(&locked, permissions).unwrap();

    let result = go(&project, &settings(dir.join("a.mp4"), "libx264"));
    assert!(matches!(result, Err(ExportError::UnknownEncoder(_))));

    let mut odd = out("a.mp4");
    odd.options.short_side = Some(721);
    let refused = go(&project, &odd);
    assert!(matches!(refused, Err(ExportError::Conflict(_))));

    // เครื่องที่ไม่มีการ์ดของค่ายนั้น
    let status = encoders::check_all(&TOOLS);
    if let Some(broken) = status.iter().find(|e| !e.usable && e.codec == Codec::H264) {
        let result = go(&project, &settings(dir.join("a.mp4"), broken.name));
        assert!(
            matches!(result, Err(ExportError::Encoder { .. })),
            "{result:?}"
        );
    }

    std::fs::remove_file(&source).unwrap();
    let result = go(&project, &out("a.mp4"));
    assert!(matches!(result, Err(ExportError::MissingMedia(m)) if m == [source]));
    assert_eq!(files(&dir), ["locked.mp4"]);
}

/// ไฟล์ต้นฉบับที่เสียต้องหยุดพร้อมสาเหตุ ห้ามได้วิดีโอที่มีภาพดำแทน
#[test]
fn a_broken_source_stops_the_export() {
    let dir = folder("broken");
    let source = numbered(&dir, 1);
    let project = history(FPS30, &[&source]).current();
    std::fs::write(&source, "not a video").unwrap();
    let result = go(&project, &settings(dir.join("a.mp4"), "libopenh264"));
    assert!(matches!(result, Err(ExportError::Media(_))), "{result:?}");
    assert_eq!(files(&dir), ["numbered.mp4"]);
}

/// ภาพที่ Export ต้องตรงกับ Preview ที่ความละเอียดเดียวกัน แม้มีหลาย track และค่าภาพครบทุกตัว
#[test]
fn export_matches_the_preview_with_layers_and_keyframes() {
    use ve_core::timeline::TrackKind;
    use ve_core::transform::ParamKind;
    use ve_media::decode::PreviewQuality;
    use ve_media::timeline_video::TimelineVideo;

    let dir = folder("layers");
    let wide = dir.join("wide.mkv");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=1280x720:r=30:d=2",
            "-c:v",
            "ffv1",
        ],
        &wide,
    );
    let narrow = dir.join("narrow.mkv");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=s=640x480:r=30:d=2",
            "-c:v",
            "ffv1",
        ],
        &narrow,
    );
    let mut h = history(FPS30, &[&wide]);
    let mut settings_720 = h.current().settings.clone();
    (settings_720.width, settings_720.height) = (1280, 720);
    h.apply(Command::ChangeSettings(settings_720)).unwrap();
    run(
        &mut h,
        T::AddTrack {
            kind: TrackKind::Visual,
        },
    );
    let media = MediaRef {
        id: Uuid::new_v4(),
        path: narrow.clone(),
        size_bytes: 0,
        fingerprint: String::new(),
        info: probe::probe(&TOOLS, &narrow).unwrap(),
    };
    let id = media.id;
    h.apply(Command::AddMedia(vec![media])).unwrap();
    let top_track = h
        .current()
        .tracks
        .iter()
        .rev()
        .find(|t| t.kind == TrackKind::Visual)
        .unwrap()
        .id;
    run(
        &mut h,
        T::Place {
            media: vec![id],
            at: Some(0),
            track: Some(top_track),
            mode: None,
        },
    );
    let top = h.current().find_track(top_track).unwrap().clips[0].id;
    for (param, value) in [
        (ParamKind::Rotation, -20.0),
        (ParamKind::CropRight, 15.0),
        (ParamKind::Opacity, 70.0),
    ] {
        run(
            &mut h,
            T::SetParam {
                clips: vec![top],
                param,
                value,
                frame: 0,
            },
        );
    }
    // เลื่อนและย่อตาม Keyframe
    for frame in [0, 50] {
        run(
            &mut h,
            T::ToggleKeyframe {
                clips: vec![top],
                param: ParamKind::X,
                frame,
            },
        );
        run(
            &mut h,
            T::ToggleKeyframe {
                clips: vec![top],
                param: ParamKind::Scale,
                frame,
            },
        );
    }
    run(
        &mut h,
        T::SetParam {
            clips: vec![top],
            param: ParamKind::X,
            value: 300.0,
            frame: 50,
        },
    );
    run(
        &mut h,
        T::SetParam {
            clips: vec![top],
            param: ParamKind::Scale,
            value: 40.0,
            frame: 50,
        },
    );
    let project = h.current();

    let output = dir.join("layers.mp4");
    let export_settings = settings(output.clone(), usable(&[Codec::H264])[0]);
    go(&project, &export_settings).unwrap();

    let size = FrameSize::preview(&project.settings, PreviewQuality::Full);
    assert_eq!((size.width(), size.height()), (1280, 720));
    for frame in [0_i64, 25, 50] {
        let mut preview = Vec::new();
        TimelineVideo::new(TOOLS.clone(), project.clone(), size, frame)
            .read_into(&mut preview)
            .unwrap();
        let mut exported = Vec::new();
        let mut stream = FrameStream::at(&TOOLS, &output, FPS30.ticks(frame), size, FPS30).unwrap();
        assert!(stream.read_into(&mut exported).unwrap());
        let luma = 1280 * 720;
        let mse = preview[..luma]
            .iter()
            .zip(&exported[..luma])
            .map(|(a, b)| f64::from(a.abs_diff(*b)).powi(2))
            .sum::<f64>()
            / luma as f64;
        let psnr = 10.0 * (255.0_f64.powi(2) / mse.max(1e-9)).log10();
        println!("frame {frame}: PSNR {psnr:.1} dB");
        // ต่างกันเพียงการบีบอัดของ H.264
        assert!(psnr > 35.0, "frame {frame}: {psnr}");
    }
}

fn luma_psnr(a: &[u8], b: &[u8], luma: usize) -> f64 {
    let mse = a[..luma]
        .iter()
        .zip(&b[..luma])
        .map(|(x, y)| f64::from(x.abs_diff(*y)).powi(2))
        .sum::<f64>()
        / luma as f64;
    10.0 * (255.0_f64.powi(2) / mse.max(1e-9)).log10()
}

#[test]
fn effect_order_changes_preview_and_export_alike() {
    use ve_core::effect::{EffectKind, INTENSITY};
    use ve_media::decode::PreviewQuality;
    use ve_media::timeline_video::TimelineVideo;

    let dir = folder("effects");
    let source = dir.join("source.mkv");
    ffmpeg(
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=1280x720:r=30:d=2",
            "-c:v",
            "ffv1",
        ],
        &source,
    );
    let mut h = history(FPS30, &[&source]);
    let mut settings_720 = h.current().settings.clone();
    (settings_720.width, settings_720.height) = (1280, 720);
    h.apply(Command::ChangeSettings(settings_720)).unwrap();
    let clip = h.current().tracks[0].clips[0].id;
    for kind in [
        EffectKind::Blur,
        EffectKind::Sharpen,
        EffectKind::Vignette,
        EffectKind::Glow,
    ] {
        run(
            &mut h,
            T::AddEffect {
                clips: vec![clip],
                kind,
            },
        );
    }
    let ids: Vec<_> = h.current().tracks[0].clips[0]
        .effects
        .iter()
        .map(|e| e.id)
        .collect();
    let set = |h: &mut History, effect, key: &str, value, frame| {
        run(
            h,
            T::SetEffectParam {
                clip,
                effect,
                key: key.into(),
                value,
                frame,
            },
        );
    };
    set(&mut h, ids[0], "radius", 12.0, 0);
    set(&mut h, ids[1], "amount", 300.0, 0);
    set(&mut h, ids[1], "radius", 4.0, 0);
    // แสงค่อย ๆ แรงขึ้นตาม Keyframe
    for frame in [0, 50] {
        run(
            &mut h,
            T::ToggleEffectKeyframe {
                clip,
                effect: ids[3],
                key: INTENSITY.into(),
                frame,
            },
        );
    }
    set(&mut h, ids[3], INTENSITY, 0.0, 0);
    let blur_first = h.current();
    run(
        &mut h,
        T::MoveEffect {
            clip,
            effect: ids[1],
            to: 0,
        },
    );
    let sharpen_first = h.current();

    let size = FrameSize::preview(&blur_first.settings, PreviewQuality::Full);
    let luma = 1280 * 720;
    let frame_of = |project: &Arc<Project>, name: &str, frame: i64| {
        let mut preview = Vec::new();
        TimelineVideo::new(TOOLS.clone(), project.clone(), size, frame)
            .read_into(&mut preview)
            .unwrap();
        let output = dir.join(name);
        if !output.exists() {
            let s = settings(output.clone(), usable(&[Codec::H264])[0]);
            go(project, &s).unwrap();
        }
        let mut exported = Vec::new();
        let mut stream = FrameStream::at(&TOOLS, &output, FPS30.ticks(frame), size, FPS30).unwrap();
        assert!(stream.read_into(&mut exported).unwrap());
        (preview, exported)
    };
    for frame in [0_i64, 25, 50] {
        let (preview_a, export_a) = frame_of(&blur_first, "blur-first.mp4", frame);
        let (preview_b, export_b) = frame_of(&sharpen_first, "sharpen-first.mp4", frame);
        let same_a = luma_psnr(&preview_a, &export_a, luma);
        let same_b = luma_psnr(&preview_b, &export_b, luma);
        let swapped_preview = luma_psnr(&preview_a, &preview_b, luma);
        let swapped_export = luma_psnr(&export_a, &export_b, luma);
        println!(
            "frame {frame}: preview vs export {same_a:.1} / {same_b:.1} dB, \
             swapped order preview {swapped_preview:.1} dB, export {swapped_export:.1} dB"
        );
        assert!(same_a > 35.0 && same_b > 35.0);
        // ลำดับที่ต่างกันให้ภาพต่างกันมากกว่าที่การบีบอัดทำ (ค่าต่างมากกว่าราว 4 เท่า) ทั้ง Preview และ Export
        assert!(swapped_preview < same_a.min(same_b) - 12.0, "preview");
        assert!(swapped_export < same_a.min(same_b) - 12.0, "export");
        let mean = |x: &[u8], y: &[u8]| {
            x[..luma]
                .iter()
                .zip(&y[..luma])
                .map(|(a, b)| f64::from(a.abs_diff(*b)))
                .sum::<f64>()
                / luma as f64
        };
        let (mean_preview, mean_export) =
            (mean(&preview_a, &preview_b), mean(&export_a, &export_b));
        println!(
            "frame {frame}: mean difference preview {mean_preview:.2}, export {mean_export:.2}"
        );
        assert!(mean_preview > 0.5 && mean_export > 0.5);
    }
}

#[test]
fn transitions_export_as_previewed() {
    use ve_core::edit::Edge;
    use ve_core::transition::TransitionKind;
    use ve_media::decode::PreviewQuality;
    use ve_media::timeline_video::TimelineVideo;

    let dir = folder("transitions");
    let sources = ["testsrc2", "testsrc"].map(|name| {
        let path = dir.join(format!("{name}.mkv"));
        let graph = format!("{name}=s=640x360:r=30:d=1");
        ffmpeg(&["-f", "lavfi", "-i", &graph, "-c:v", "ffv1"], &path);
        path
    });
    let mut h = history(FPS30, &[&sources[0], &sources[1]]);
    let mut small = h.current().settings.clone();
    (small.width, small.height) = (640, 360);
    h.apply(Command::ChangeSettings(small)).unwrap();
    let ids: Vec<_> = h.current().tracks[0].clips.iter().map(|c| c.id).collect();
    for (clip, edge, kind) in [
        (ids[0], Edge::Start, TransitionKind::FadeIn),
        (ids[1], Edge::Start, TransitionKind::Zoom),
        (ids[1], Edge::End, TransitionKind::DipToBlack),
    ] {
        run(
            &mut h,
            T::SetTransition {
                clips: vec![clip],
                edge,
                kind,
                duration: Some(14),
            },
        );
    }
    let project = h.current();
    let output = dir.join("out.mp4");
    let s = settings(output.clone(), usable(&[Codec::H264])[0]);
    let done = go(&project, &s).unwrap();
    drop(done);
    let size = FrameSize::preview(&project.settings, PreviewQuality::Full);
    for frame in [0_i64, 6, 20, 26, 30, 34, 50, 59] {
        let mut preview = Vec::new();
        TimelineVideo::new(TOOLS.clone(), project.clone(), size, frame)
            .read_into(&mut preview)
            .unwrap();
        let mut exported = Vec::new();
        let mut stream = FrameStream::at(&TOOLS, &output, FPS30.ticks(frame), size, FPS30).unwrap();
        assert!(stream.read_into(&mut exported).unwrap());
        let psnr = luma_psnr(&preview, &exported, 640 * 360);
        println!("frame {frame}: PSNR {psnr:.1} dB");
        assert!(psnr > 33.0, "frame {frame}: {psnr}");
    }
}

/// ข้อความทุกแบบสำเร็จรูปส่งออกมาเหมือนที่เห็นใน Preview รวมช่วงที่กำลังเคลื่อนไหว
#[test]
fn texts_export_as_previewed() {
    use ve_core::text::title_presets;
    use ve_media::decode::PreviewQuality;
    use ve_media::timeline_video::TimelineVideo;

    let dir = folder("texts");
    let mut h = history(FPS30, &[]);
    let mut small = h.current().settings.clone();
    (small.width, small.height) = (640, 360);
    h.apply(Command::ChangeSettings(small)).unwrap();
    let mut frames = Vec::new();
    for (i, preset) in title_presets().iter().enumerate() {
        let (text, x, y) = preset.fitted(640, 360);
        let at = i as i64 * 40;
        frames.extend([at + 5, at + 25]);
        let text = Box::new(text);
        run(&mut h, T::AddText { text, x, y, at });
    }
    // ไม่มีไฟล์สื่อเลย มีแต่ข้อความก็ส่งออกได้
    let project = h.current();
    let output = dir.join("out.mp4");
    let s = settings(output.clone(), usable(&[Codec::H264])[0]);
    drop(go(&project, &s).unwrap());
    let size = FrameSize::preview(&project.settings, PreviewQuality::Full);
    for frame in frames {
        let mut preview = Vec::new();
        TimelineVideo::new(TOOLS.clone(), project.clone(), size, frame)
            .read_into(&mut preview)
            .unwrap();
        assert!(
            preview[..640 * 360].iter().any(|v| *v > 60),
            "frame {frame} is empty"
        );
        let mut exported = Vec::new();
        let mut stream = FrameStream::at(&TOOLS, &output, FPS30.ticks(frame), size, FPS30).unwrap();
        assert!(stream.read_into(&mut exported).unwrap());
        let psnr = luma_psnr(&preview, &exported, 640 * 360);
        println!("frame {frame}: PSNR {psnr:.1} dB");
        assert!(psnr > 33.0, "frame {frame}: {psnr}");
    }
}

/// Color ที่มี Keyframe และเส้นโค้งส่งออกมาเหมือนที่เห็นใน Preview และการเทียบก่อน/หลังไม่ติดไปใน Export
#[test]
fn colour_exports_as_previewed_and_compare_stays_in_the_preview() {
    use ve_media::decode::PreviewQuality;
    use ve_media::timeline_video::{Compare, TimelineVideo};

    let dir = folder("color");
    let source = dir.join("source.mkv");
    let graph = "testsrc2=s=640x360:r=30:d=1";
    ffmpeg(&["-f", "lavfi", "-i", graph, "-c:v", "ffv1"], &source);
    let mut h = history(FPS30, &[&source]);
    let mut small = h.current().settings.clone();
    (small.width, small.height) = (640, 360);
    h.apply(Command::ChangeSettings(small)).unwrap();
    let plain = h.current();
    let clip = plain.tracks[0].clips[0].id;
    let effect = uuid::Uuid::nil();
    let set = |key: &str, value, frame| T::SetEffectParam {
        clip,
        effect,
        key: key.into(),
        value,
        frame,
    };
    run(&mut h, set("temperature", 40.0, 0));
    run(
        &mut h,
        T::ToggleEffectKeyframe {
            clip,
            effect,
            key: "exposure".into(),
            frame: 0,
        },
    );
    run(&mut h, set("exposure", -1.5, 29));
    let points = vec![[0.0, 0.1], [0.5, 0.6], [1.0, 0.9]];
    run(
        &mut h,
        T::SetEffectCurve {
            clip,
            effect,
            curve: "master".into(),
            points,
        },
    );
    let project = h.current();
    let output = dir.join("out.mp4");
    let s = settings(output.clone(), usable(&[Codec::H264])[0]);
    go(&project, &s).unwrap();

    let size = FrameSize::preview(&project.settings, PreviewQuality::Full);
    let picture = |project: &Arc<Project>, frame, compare: Compare| {
        let mut out = Vec::new();
        TimelineVideo::new(TOOLS.clone(), project.clone(), size, frame)
            .with_compare(compare)
            .read_into(&mut out)
            .unwrap();
        out
    };
    for frame in [0_i64, 14, 29] {
        let after = picture(&project, frame, Compare::default());
        let before = picture(&plain, frame, Compare::default());
        let mut exported = Vec::new();
        let mut stream = FrameStream::at(&TOOLS, &output, FPS30.ticks(frame), size, FPS30).unwrap();
        assert!(stream.read_into(&mut exported).unwrap());
        let same = luma_psnr(&after, &exported, 640 * 360);
        let changed = luma_psnr(&after, &before, 640 * 360);
        println!("frame {frame}: preview vs export {same:.1} dB, before vs after {changed:.1} dB");
        assert!(same > 33.0 && changed < same - 8.0);

        let compare = Compare::default();
        compare.set(0.5);
        let split = picture(&project, frame, compare.clone());
        for y in 0..360 {
            let row = y * 640;
            assert_eq!(split[row..row + 320], before[row..row + 320]);
            assert_eq!(split[row + 320..row + 640], after[row + 320..row + 640]);
        }
        compare.set(1.0);
        assert_eq!(picture(&project, frame, compare), before);
    }
}

/// เกณฑ์ของ M9: เสียงก่อนเข้ารหัสตรงกับ Preview ทุก sample
#[test]
fn sound_is_exported_exactly_as_previewed() {
    let dir = folder("same sound");
    let video = numbered(&dir, 4);
    let tone = dir.join("tone.wav");
    let source =
        "aevalsrc='0.4*sin(2*PI*(200+100*t)*t)*gt(sin(9*t),0)|0.3*sin(2*PI*330*t):s=44100:d=5'";
    ffmpeg(&["-f", "lavfi", "-i", source], &tone);
    let mut h = history(
        FrameRate {
            num: 30_000,
            den: 1001,
        },
        &[&video, &tone],
    );
    run(
        &mut h,
        T::Split {
            at: 40,
            clips: vec![],
        },
    );
    let project = h.current();
    let sound: Vec<_> = project.tracks[1].clips.iter().map(|c| c.id).collect();
    assert_eq!(sound.len(), 3);
    let middle = sound[1];
    let set = |value, frame| T::SetVolume {
        clips: vec![middle],
        value,
        frame,
    };
    run(
        &mut h,
        T::ToggleVolumeKeyframe {
            clips: vec![middle],
            frame: 50,
        },
    );
    run(&mut h, set(-20.0, 90));
    run(
        &mut h,
        T::SetTransition {
            clips: vec![sound[2]],
            edge: Edge::Start,
            kind: TransitionKind::CrossDissolve,
            duration: Some(20),
        },
    );
    let track = project.tracks[1].id;
    run(
        &mut h,
        T::ApplyFilters {
            track: Some(track),
            filters: FilterKind::ALL.map(Filter::new).to_vec(),
            replace: true,
        },
    );
    run(
        &mut h,
        T::SetMix {
            track: Some(track),
            gain_db: Some(3.0),
            input_db: Some(-2.0),
            pan: Some(-30.0),
        },
    );
    run(
        &mut h,
        T::AddFilter {
            track: None,
            kind: FilterKind::Limiter,
        },
    );
    let project = h.current();
    let preview = ve_playback::mixed_sound(&TOOLS, &project, 0).unwrap();
    let export = ve_export::mixed_sound(&TOOLS, &project).unwrap();
    let rate = project.settings.sample_rate;
    let expected = project.settings.frame_rate.samples(project.end(), rate) as usize * 2;
    assert_eq!((preview.len(), export.len()), (expected, expected));
    assert!(preview == export, "the preview and the export differ");
    assert!(export.iter().any(|s| s.abs() > 0.05));
}

/// วางแผนแบบเดียวกับหน้าจอ แล้วส่งออกด้วยตัวเข้ารหัสที่แผนเลือก
fn go_planned(project: &Arc<Project>, output: PathBuf, options: ExportOptions) -> Finished {
    let plan = plan(&project.settings, project.end(), options, Some(&ENCODERS));
    assert!(plan.adjusted.is_empty(), "{:?}", plan.adjusted);
    let settings = ExportSettings {
        output,
        encoder: plan.encoder.unwrap_or_default(),
        range: None,
        options: plan.options,
    };
    let finished = go(project, &settings).unwrap_or_else(|e| panic!("{settings:?}: {e}"));
    assert_eq!(finished.frames, plan.frames);
    finished
}

/// ทุก Preset ที่มากับโปรแกรม ทั้งด้วยการ์ดจอ (ถ้ามี) และด้วย CPU ต้องผ่านการตรวจไฟล์อัตโนมัติ
#[test]
fn every_builtin_preset_exports_and_passes_the_check() {
    let dir = folder("presets");
    let source = numbered_with_sound(&dir);
    let project = history(FPS30, &[&source]).current();
    for preset in builtin_presets() {
        if preset.options.container.is_sound() {
            let extension = preset.options.container.extension();
            let output = dir.join(format!("{}.{extension}", preset.name));
            go_planned(&project, output.clone(), preset.options);
            assert!(probe::probe(&TOOLS, &output).unwrap().video.is_none());
            continue;
        }
        for backend in [None, Some(EncoderBackend::Software)] {
            let options = ExportOptions {
                backend,
                ..preset.options.clone()
            };
            let output = dir.join(format!("{} {backend:?}.mp4", preset.name));
            let finished = go_planned(&project, output.clone(), options);
            let video = probe::probe(&TOOLS, &output).unwrap().video.unwrap();
            let side = preset.options.short_side.unwrap_or(1080);
            assert_eq!(video.height, side, "{}", preset.name);
            // ย่อกลับแล้วต้องได้เฟรมเดิมครบตามลำดับ
            let all: Vec<u32> = (0..30).collect();
            assert_eq!(indexes(&output, FPS30), all, "{}", preset.name);
            println!(
                "{} {backend:?}: {} bytes {:.1}s",
                preset.name, finished.bytes, finished.seconds
            );
        }
    }
}

/// วิดีโอ 1 วินาทีที่ฝังหมายเลขเฟรมและมีเสียง
fn numbered_with_sound(dir: &Path) -> PathBuf {
    let silent = numbered(dir, 1);
    let path = dir.join("numbered-sound.mkv");
    let silent = silent.to_str().unwrap().to_owned();
    let sound = "sine=440:r=48000:d=1";
    ffmpeg(
        &[
            "-i", &silent, "-f", "lavfi", "-i", sound, "-c:v", "copy", "-c:a", "flac",
        ],
        &path,
    );
    path
}

/// ทุกคู่ของชนิดไฟล์กับ Codec ที่หน้าจอยอมให้เลือก ต้องส่งออกได้จริง
#[test]
fn every_allowed_file_combination_works() {
    let dir = folder("containers");
    let source = numbered_with_sound(&dir);
    let project = history(FPS30, &[&source]).current();
    let all: Vec<u32> = (0..30).collect();
    use AudioCodec::{Aac, Flac, Opus, Pcm};
    let mut jobs = Vec::new();
    for (container, codecs, sounds) in [
        (
            Container::Mp4,
            &[Codec::H264, Codec::H265, Codec::Av1][..],
            &[Aac][..],
        ),
        (Container::Mov, &[Codec::H264, Codec::H265], &[Aac, Pcm]),
        (
            Container::Mkv,
            &[Codec::H264, Codec::H265, Codec::Av1],
            &[Aac, Opus, Flac, Pcm],
        ),
    ] {
        for codec in codecs {
            for audio_codec in sounds {
                for ten_bit in [false, true] {
                    // 10-bit ของ H.265 ต้องมีการ์ดจอ
                    let possible = match codec {
                        Codec::H264 => false,
                        Codec::H265 => usable(&[Codec::H265]).len() > 1,
                        Codec::Av1 => true,
                    };
                    if ten_bit && (!possible || *audio_codec != Aac) {
                        continue;
                    }
                    jobs.push(ExportOptions {
                        container,
                        codec: *codec,
                        audio_codec: *audio_codec,
                        ten_bit,
                        short_side: Some(720),
                        ..ExportOptions::default()
                    });
                }
            }
        }
    }
    for (i, options) in jobs.into_iter().enumerate() {
        let what = format!("{options:?}");
        let output = dir.join(format!("{i}.{}", options.container.extension()));
        go_planned(&project, output.clone(), options);
        assert_eq!(indexes(&output, FPS30), all, "{what}");
    }
}

/// เสียงทุกแบบในทุกชนิดไฟล์ต้องเริ่มตรงกับภาพ
#[test]
fn every_sound_codec_stays_in_sync() {
    let dir = folder("sync-all");
    let source = beep(&dir);
    let project = history(FPS30, &[&source]).current();
    for (container, audio_codec, sample_rate) in [
        (Container::Mp4, AudioCodec::Aac, None),
        (Container::Mp4, AudioCodec::Aac, Some(96_000)),
        (Container::Mov, AudioCodec::Aac, Some(44_100)),
        (Container::Mov, AudioCodec::Pcm, None),
        (Container::Mkv, AudioCodec::Aac, None),
        (Container::Mkv, AudioCodec::Opus, None),
        (Container::Mkv, AudioCodec::Flac, Some(44_100)),
        (Container::Mkv, AudioCodec::Pcm, Some(96_000)),
    ] {
        let output = dir.join(format!(
            "{container:?}-{audio_codec:?}.{}",
            container.extension()
        ));
        let options = ExportOptions {
            container,
            audio_codec,
            sample_rate,
            short_side: Some(720),
            frame_rate: Some(FrameRate { num: 60, den: 1 }),
            backend: Some(EncoderBackend::Software),
            ..ExportOptions::default()
        };
        go_planned(&project, output.clone(), options);
        let sound = sound_starts(&output);
        let picture = picture_starts(&output);
        assert!(
            (sound - picture).abs() < 0.004,
            "{container:?} {audio_codec:?}: sound {sound} picture {picture}"
        );
    }
}

/// เวลาที่ภาพเปลี่ยนเป็นขาว อ่านจากเวลาจริงในไฟล์
fn picture_starts(path: &Path) -> f64 {
    let filter = "blackdetect=d=0.1:pix_th=0.3";
    let out = Process::new(&TOOLS.ffmpeg)
        .args(["-copyts", "-i"])
        .arg(path)
        .args(["-map", "0:v", "-vf", filter, "-f", "null", "-"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    let (_, after) = text.split_once("black_end:").expect("a black part");
    after.split_whitespace().next().unwrap().parse().unwrap()
}

/// เวลาที่เสียงเริ่ม อ่านจากเวลาจริงในไฟล์
fn sound_starts(path: &Path) -> f64 {
    let out = Process::new(&TOOLS.ffmpeg)
        .args(["-copyts", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:a",
            "-af",
            "silencedetect=n=-20dB:d=0.1",
            "-f",
            "null",
            "-",
        ])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    let (_, after) = text.split_once("silence_end: ").expect("a silent part");
    after.split_whitespace().next().unwrap().parse().unwrap()
}

/// เปลี่ยน frame rate แล้วภาพยังตรงเวลา ไม่เพี้ยนสะสม
#[test]
fn another_frame_rate_keeps_the_timing() {
    let dir = folder("rates");
    let source = numbered(&dir, 4);
    let project = history(FPS30, &[&source]).current();
    for (num, den) in [(60, 1), (24, 1), (24_000, 1001), (25, 1)] {
        let rate = FrameRate { num, den };
        let output = dir.join(format!("{num}.mp4"));
        let options = ExportOptions {
            frame_rate: Some(rate),
            short_side: Some(720),
            ..ExportOptions::default()
        };
        go_planned(&project, output.clone(), options);
        let wanted: Vec<u32> = (0..output_frames(FPS30, rate, 120))
            .map(|f| source_frame(FPS30, rate, f) as u32)
            .collect();
        assert_eq!(indexes(&output, rate), wanted, "{num}/{den}");
    }
}

fn ranged(output: PathBuf, options: ExportOptions, start: i64, end: i64) -> ExportSettings {
    ExportSettings {
        range: Some(ExportRange { start, end }),
        options,
        ..settings(output, "libopenh264")
    }
}

/// ส่งออกเฉพาะช่วงได้เฟรมของช่วงนั้นพอดี และเสียงยังตรงกับภาพ
#[test]
fn a_range_has_exactly_its_own_frames_and_sound() {
    let dir = folder("range");
    let project = history(FPS30, &[&numbered(&dir, 4)]).current();
    let output = dir.join("part.mp4");
    let options = ExportOptions {
        short_side: Some(720),
        ..ExportOptions::default()
    };
    let finished = go(&project, &ranged(output.clone(), options.clone(), 37, 80)).unwrap();
    assert_eq!(finished.frames, 43);
    assert_eq!(indexes(&output, FPS30), (37..80).collect::<Vec<_>>());
    // ท้ายช่วงที่เลย Timeline ถูกตัดที่ท้าย Timeline
    let slow = ExportOptions {
        frame_rate: Some(FrameRate { num: 15, den: 1 }),
        ..options.clone()
    };
    go(&project, &ranged(output.clone(), slow, 100, 999)).unwrap();
    let shown = indexes(&output, FrameRate { num: 15, den: 1 });
    assert_eq!(shown, (100..120).step_by(2).collect::<Vec<_>>());
    for (start, end) in [(50, 50), (60, 20), (120, 500)] {
        let result = go(
            &project,
            &ranged(output.clone(), options.clone(), start, end),
        );
        assert!(matches!(result, Err(ExportError::EmptyRange)), "{result:?}");
    }

    // เสียงและภาพเริ่มพร้อมกันที่วินาทีที่ 1 เมื่อเริ่มส่งออกที่ 0.5 จึงต้องเริ่มที่ 0.5
    let project = history(FPS30, &[&beep(&dir)]).current();
    go(&project, &ranged(output.clone(), options, 15, 45)).unwrap();
    let (sound, picture) = (sound_starts(&output), picture_starts(&output));
    assert!((sound - 0.5).abs() < 0.004 && (picture - 0.5).abs() < 0.004);
}

/// ไฟล์เสียงทุกชนิดเปิดได้ ไม่มีภาพ และเสียงอยู่ตรงเวลา
#[test]
fn sound_alone_is_exported_in_every_format() {
    let dir = folder("sound-only");
    let mut h = history(FPS30, &[&beep(&dir)]);
    for container in Container::SOUND {
        for (start, end, wanted) in [(0, 60, 1.0), (15, 45, 0.5)] {
            let output = dir.join(format!("{start}.{}", container.extension()));
            let options = ExportOptions {
                container,
                ..ExportOptions::default()
            };
            go(&h.current(), &ranged(output.clone(), options, start, end)).unwrap();
            let info = probe::probe(&TOOLS, &output).unwrap();
            assert!(info.video.is_none() && info.audio.is_some());
            let begins = sound_starts(&output);
            // -copyts อ่านเวลาดิบ จึงรวมส่วนที่ MP3 เติมไว้ด้านหน้า
            assert!(
                (begins - wanted).abs() < 0.03,
                "{container:?} starts at {begins}"
            );
        }
    }
    let track = h.current().tracks[1].id;
    run(
        &mut h,
        T::SetTrack {
            track,
            locked: None,
            hidden: None,
            muted: Some(true),
            solo: None,
            gain_db: None,
        },
    );
    let wav = ExportOptions {
        container: Container::Wav,
        ..ExportOptions::default()
    };
    let output = dir.join("silent.wav");
    let result = go(&h.current(), &ranged(output.clone(), wav, 0, 60));
    assert!(matches!(result, Err(ExportError::NoSound)), "{result:?}");
    assert!(!output.exists());
}
