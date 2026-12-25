//! Proxy ต้องให้เฟรมและสีเดียวกับต้นฉบับ
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::channel;
use std::sync::{Arc, LazyLock};
use std::time::Duration;
use uuid::Uuid;
use ve_core::media::{FrameRate, MediaRef};
use ve_core::{Command, History, Project, Settings, TimelineCommand};
use ve_media::cache::Cache;
use ve_media::decode::{FrameSize, PreviewQuality};
use ve_media::proxy::{self, Proxies, ProxyEvent};
use ve_media::timeline_video::TimelineVideo;
use ve_media::{FfmpegTools, import, test_pattern, waveform};

static TOOLS: LazyLock<FfmpegTools> =
    LazyLock::new(|| FfmpegTools::locate(None).expect("run scripts/fetch-ffmpeg.ps1 first"));

fn dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ffmpeg(args: &[&str], output: &Path) {
    let mut cmd = Process::new(&TOOLS.ffmpeg);
    cmd.args(["-v", "error", "-y"]).args(args).arg(output);
    assert!(cmd.status().unwrap().success(), "{output:?}");
}

fn frames(media: &MediaRef, proxies: Option<&Path>, from: i64, count: usize) -> Vec<Vec<u8>> {
    let settings = Settings {
        width: 1920,
        height: 1080,
        frame_rate: FrameRate { num: 30, den: 1 },
        sample_rate: 48_000,
    };
    let size = FrameSize::preview(&settings, PreviewQuality::Half);
    let mut project = Project::new("t".into(), settings).unwrap();
    project.media.push(media.clone());
    let mut history = History::opened(project);
    let media = vec![media.id];
    let place = TimelineCommand::Place {
        media,
        at: None,
        track: None,
        mode: None,
    };
    history.apply(Command::Timeline(place)).unwrap();
    let mut video = TimelineVideo::new(TOOLS.clone(), history.current(), size, from)
        .with_proxies(proxies.map(Path::to_path_buf));
    (0..count)
        .map(|_| {
            let mut frame = Vec::new();
            video.read_into(&mut frame).unwrap();
            frame
        })
        .collect()
}

#[test]
fn a_proxy_shows_the_same_frame_at_every_position() {
    let dir = dir("proxy frames");
    let numbered = dir.join("numbered.mp4");
    let encoder = ["-c:v", "mpeg4", "-b:v", "20M", "-bf", "2", "-g", "60"];
    test_pattern::generate(&TOOLS, &numbered, 4, &encoder).unwrap();
    let input = numbered.to_str().unwrap();

    let vfr = dir.join("vfr.mp4");
    let drop = "select='not(eq(mod(n,7),3))'";
    let codec = ["-c:v", "mpeg4", "-b:v", "20M"];
    ffmpeg(
        &[&["-i", input, "-vf", drop, "-fps_mode", "vfr"], &codec[..]].concat(),
        &vfr,
    );
    // ภาพเริ่มหลังเสียง 0.4 วินาที
    let late = dir.join("late.mkv");
    let tone = "sine=d=4:r=48000";
    let args = ["-itsoffset", "0.4", "-i", input, "-f", "lavfi", "-i", tone];
    let maps = ["-map", "0:v", "-map", "1:a", "-c:v", "copy"];
    ffmpeg(&[&args[..], &maps[..]].concat(), &late);

    for path in [numbered, vfr, late] {
        let media = import::inspect(&TOOLS, &path).unwrap();
        let cache = dir.join("proxies");
        let go = AtomicBool::new(false);
        let made = proxy::create(&TOOLS, &media, &cache, &go, |_| {}).unwrap();
        assert_eq!(made.unwrap(), proxy::playable(Some(&cache), &media));
        for from in [0, 1, 11, 13, 29, 60, 61, 100, 113] {
            let read = |proxies| -> Vec<u32> {
                let frames = frames(&media, proxies, from, 4);
                let index = |f: &Vec<u8>| test_pattern::read_index(f, 960);
                frames.iter().map(index).collect()
            };
            assert_eq!(
                read(Some(cache.as_path())),
                read(None),
                "{path:?} at {from}"
            );
        }
    }
}

#[test]
fn a_proxy_keeps_colours_and_shape() {
    let dir = dir("proxy colours");
    let bars = "smptebars=s=3840x2160:r=30:d=1";
    let tagged = "setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv";
    let codec = ["-c:v", "mpeg4", "-q:v", "2"];
    let cases = [
        ("untagged.mp4", "null", "yuv420p"),
        ("bt709.mp4", tagged, "yuv420p"),
        ("tall.mp4", "scale=1080:1920,setsar=4/3", "yuv420p"),
    ];
    for (name, filter, format) in cases {
        let path = dir.join(name);
        let input = ["-f", "lavfi", "-i", bars, "-vf", filter, "-pix_fmt", format];
        ffmpeg(&[&input[..], &codec[..]].concat(), &path);
        let media = import::inspect(&TOOLS, &path).unwrap();
        let cache = dir.join("proxies");
        proxy::create(&TOOLS, &media, &cache, &AtomicBool::new(false), |_| {}).unwrap();
        let original = &frames(&media, None, 0, 1)[0];
        let small = &frames(&media, Some(&cache), 0, 1)[0];
        let differences = original
            .iter()
            .zip(small)
            .map(|(a, b)| a.abs_diff(*b) as u64);
        let mean = differences.sum::<u64>() as f64 / original.len() as f64;
        assert!(mean < 1.5, "{name}: mean difference {mean:.2}");
    }
}

#[test]
fn the_queue_reports_progress_and_respects_cancel() {
    let dir = dir("proxy queue");
    let video = |name: &str, size: &str, seconds: u32| {
        let path = dir.join(name);
        let input = format!("testsrc2=s={size}:r=30:d={seconds}");
        let args = ["-f", "lavfi", "-i", &input, "-c:v", "mpeg4", "-q:v", "5"];
        ffmpeg(&args, &path);
        import::inspect(&TOOLS, &path).unwrap()
    };
    let large = video("large.mp4", "3840x2160", 2);
    let slow = video("slow.mp4", "3840x2162", 8);
    let hd = video("hd.mp4", "1920x1080", 1);
    let small = video("small.mp4", "640x360", 1);

    let cache = Arc::new(Cache::new(&dir.join("cache"), u64::MAX));
    std::fs::create_dir_all(&cache.proxies).unwrap();
    let leftover = cache.proxies.join("x.1.partial.mov");
    std::fs::write(&leftover, "x").unwrap();
    let proxies = Proxies::start(Some(TOOLS.clone()), cache.clone());
    assert!(!leftover.exists());

    let (send, events) = channel();
    proxies.attach(Box::new(move |e| {
        let _ = send.send(e);
    }));
    let until = |wanted: &dyn Fn(&proxy::ProxyStatus) -> bool| loop {
        match events.recv_timeout(Duration::from_secs(60)).unwrap() {
            ProxyEvent::Status(s) if wanted(&s) => return s,
            ProxyEvent::Status(_) => {}
            ProxyEvent::Failed(e) => panic!("{e}"),
        }
    };

    proxies.suggest(&[small.clone(), hd.clone(), large.clone()]);
    let status = until(&|s| s.current.is_none() && !s.ready.is_empty());
    assert_eq!(
        status.ready,
        vec![large.fingerprint.clone()],
        "only the large one"
    );

    proxies.suggest(std::slice::from_ref(&slow));
    until(&|s| s.current.as_ref().is_some_and(|c| c.percent > 0));
    proxies.cancel();
    let status = until(&|s| s.current.is_none());
    assert_eq!(status.ready.len(), 1);
    assert_eq!(std::fs::read_dir(&cache.proxies).unwrap().count(), 1);
    proxies.suggest(std::slice::from_ref(&slow));
    assert_eq!(proxies.request(&[small, large]), 0);
    assert_eq!(proxies.request(&[hd]), 1, "asking by hand allows HD");
    let status = until(&|s| s.current.is_none() && s.ready.len() == 2);
    assert_eq!(status.waiting, 0, "a cancelled file is not started again");
}

#[test]
fn a_waveform_lines_up_with_the_sound() {
    let dir = dir("waveform");
    let path = dir.join("tone.wav");
    let tone = "aevalsrc='if(between(t,1,1.5),0.5*sin(2*PI*440*t),0)|0':s=44100:d=3";
    ffmpeg(&["-f", "lavfi", "-i", tone], &path);
    let media = import::inspect(&TOOLS, &path).unwrap();
    let peaks = waveform::load_or_create(&TOOLS, &media, 0, &dir).unwrap();
    assert!((300..=302).contains(&peaks.len()), "{}", peaks.len());
    assert!(peaks[..98].iter().all(|p| *p < 3));
    assert!(peaks[102..148].iter().all(|p| (120..=134).contains(p)));
    assert!(peaks[152..].iter().all(|p| *p < 3));
    std::fs::remove_file(&path).unwrap();
    let again = waveform::load_or_create(&TOOLS, &media, 0, &dir).unwrap();
    assert_eq!(again, peaks, "read from the cache");
    let unknown = MediaRef {
        id: Uuid::new_v4(),
        fingerprint: "other".into(),
        ..media
    };
    assert!(waveform::load_or_create(&TOOLS, &unknown, 0, &dir).is_err());
}
