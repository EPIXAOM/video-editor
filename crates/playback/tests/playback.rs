//! เล่นจริงผ่านการ์ดเสียงของเครื่อง ใช้เสียงเบามากเพื่อไม่รบกวน
#![allow(clippy::unwrap_used)]

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use uuid::Uuid;
use ve_core::audio::{Filter, FilterKind};
use ve_core::edit::PasteItem;
use ve_core::media::{FrameRate, MediaRef};
use ve_core::timeline::TrackKind;
use ve_core::{Command, History, Project, Settings, TimelineCommand as T};
use ve_media::{FfmpegTools, probe, test_pattern};
use ve_playback::{Event, HEADER_LEN, Player, Stats};

const FPS: i64 = 30;
const PULSE_HZ: f64 = 15_000.0;
const PULSE_SECONDS: f64 = 0.05;

static TOOLS: LazyLock<FfmpegTools> =
    LazyLock::new(|| FfmpegTools::locate(None).expect("run scripts/fetch-ffmpeg.ps1 first"));
/// การเล่นพร้อมกันหลายชุดแย่ง CPU กัน ผลด้านเวลาจะผิด
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner)
}

/// หมายเลขเฟรมในภาพ และเสียงสั้นเบา ๆ ทุกต้นวินาที
fn numbered(seconds: u32) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join(format!("pulses quiet {seconds}.mp4"));
    if path.is_file() {
        return path;
    }
    let video = dir.join(format!("numbered {seconds}.mp4"));
    let encoder = ["-c:v", "libopenh264", "-b:v", "8M", "-g", "250"];
    test_pattern::generate(&TOOLS, &video, seconds, &encoder).unwrap();
    let pulses = format!(
        "aevalsrc='0.004*sin(2*PI*{PULSE_HZ}*t)*lt(mod(t,1),{PULSE_SECONDS})':s=48000:d={seconds}"
    );
    let partial = dir.join(format!("partial {seconds}.mp4"));
    let status = Process::new(&TOOLS.ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(&video)
        .args(["-f", "lavfi", "-i", &pulses])
        .args(["-map", "0:v", "-map", "1:a", "-c:v", "copy", "-c:a", "alac"])
        .arg(&partial)
        .status();
    assert!(status.unwrap().success());
    std::fs::rename(&partial, &path).unwrap();
    path
}

fn timeline(path: &Path, copies: usize) -> History {
    let settings = Settings {
        width: 1920,
        height: 1080,
        frame_rate: FrameRate { num: 30, den: 1 },
        sample_rate: 48_000,
    };
    let mut project = Project::new("t".into(), settings).unwrap();
    project.media.push(MediaRef {
        id: Uuid::new_v4(),
        path: path.to_path_buf(),
        size_bytes: 0,
        fingerprint: String::new(),
        info: probe::probe(&TOOLS, path).unwrap(),
    });
    let media = vec![project.media[0].id; copies];
    let mut history = History::opened(project);
    edit(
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

fn edit(h: &mut History, command: T) {
    h.apply(Command::Timeline(command)).unwrap();
}

struct Shown {
    at: Instant,
    index: u32,
    token: u32,
    content: u32,
}

enum Seen {
    /// ของแต่ละ track และ Master ต่อท้าย
    Levels(Vec<[f32; 2]>),
    Shown(Shown),
    State {
        playing: bool,
        frame: i64,
        stats: Stats,
    },
}

fn player(project: Arc<Project>) -> (Player, Receiver<Seen>) {
    let player = Player::new(Some(TOOLS.clone()));
    let (out, seen) = channel();
    player.set_project(Some(project));
    player.attach(Box::new(move |event| {
        let at = Instant::now();
        let _ = out.send(match event {
            Event::Levels { tracks, master } => {
                Seen::Levels(tracks.into_iter().map(|t| t.1).chain([master]).collect())
            }
            Event::Picture(message) => {
                let word = |i: usize| u32::from_le_bytes(message[i * 4..][..4].try_into().unwrap());
                assert_eq!((word(2), word(3)), (960, 540));
                Seen::Shown(Shown {
                    at,
                    index: word(0),
                    token: word(1),
                    content: test_pattern::read_index(&message[HEADER_LEN..], 960),
                })
            }
            Event::State {
                playing,
                frame,
                stats,
                ..
            } => Seen::State {
                playing,
                frame,
                stats,
            },
            Event::Problem(e) => panic!("{e}"),
        });
    }));
    (player, seen)
}

/// เก็บทุกเฟรมจนหยุดเล่น
fn until_stopped(seen: &Receiver<Seen>, limit: Duration) -> (Vec<Shown>, i64, Stats) {
    let mut shown = Vec::new();
    let mut started = false;
    loop {
        match seen.recv_timeout(limit).expect("playback stalled") {
            Seen::Shown(s) => shown.push(s),
            Seen::State { playing: true, .. } => {
                started = true;
                shown.clear();
            }
            Seen::State { frame, stats, .. } if started => return (shown, frame, stats),
            Seen::State { .. } | Seen::Levels(_) => {}
        }
    }
}

const LIMIT: Duration = Duration::from_secs(10);

#[test]
fn plays_across_cuts_without_gaps() {
    let _guard = alone();
    let mut h = timeline(&numbered(4), 2);
    for at in [20, 50, 53, 90] {
        edit(&mut h, T::Split { at, clips: vec![] });
    }
    // เหลือ 0-19, 50-52, 90-119 แล้วต่อด้วยสำเนาที่สองทั้งชิ้น
    let clips = &h.current().tracks[0].clips;
    let clips = vec![clips[1].id, clips[3].id];
    edit(&mut h, T::Delete { clips });
    edit(&mut h, T::CloseGaps);
    let expected: Vec<u32> = (0..20).chain(50..53).chain(90..120).chain(0..120).collect();
    assert_eq!(h.current().end(), expected.len() as i64);

    let (player, seen) = player(h.current());
    let started = Instant::now();
    player.play(0, 7);
    let (shown, frame, stats) = until_stopped(&seen, LIMIT);
    println!("{stats:?}, first frame after {:?}", shown[0].at - started);
    assert_eq!(frame, expected.len() as i64);
    assert_eq!(stats.gaps, 0, "sound was interrupted");
    assert!(stats.worst_late <= 1, "{stats:?}");
    assert!(shown.is_sorted_by_key(|s| s.index));
    for s in &shown {
        assert_eq!(s.content, expected[s.index as usize]);
        assert_eq!(s.token, 7);
    }
}

#[test]
fn seeking_shows_the_last_requested_frame() {
    let _guard = alone();
    let (player, seen) = player(timeline(&numbered(4), 1).current());
    for frame in 0..100 {
        player.seek(frame, frame as u32);
    }
    let mut count = 0;
    loop {
        if let Seen::Shown(s) = seen.recv_timeout(LIMIT).unwrap() {
            count += 1;
            assert_eq!(s.content, s.index);
            if s.token == 99 {
                break;
            }
        }
    }
    assert!(count < 10, "{count} frames for 100 quick seeks");
}

#[test]
fn pause_edit_and_resume_keep_the_position() {
    let _guard = alone();
    let mut h = timeline(&numbered(4), 1);
    let (player, seen) = player(h.current());
    player.play(30, 1);
    std::thread::sleep(Duration::from_millis(1200));
    // แก้ระหว่างเล่น: เล่นต่อจากเดิมด้วยข้อมูลใหม่
    edit(
        &mut h,
        T::Split {
            at: 100,
            clips: vec![],
        },
    );
    let last = h.current().tracks[0].clips[1].id;
    edit(&mut h, T::Delete { clips: vec![last] });
    player.set_project(Some(h.current()));
    let mut stopped_at = None;
    let mut indices = Vec::new();
    while stopped_at.is_none() {
        match seen.recv_timeout(LIMIT).unwrap() {
            Seen::Shown(s) => {
                assert_eq!(s.content, s.index);
                indices.push(s.index);
            }
            Seen::State { playing, frame, .. } if !playing && !indices.is_empty() && frame > 0 => {
                stopped_at = Some(frame);
            }
            Seen::State { .. } | Seen::Levels(_) => {}
        }
    }
    assert_eq!(stopped_at, Some(100));
    assert_eq!(indices.last(), Some(&99));

    player.play(10, 2);
    std::thread::sleep(Duration::from_millis(1000));
    player.pause();
    let (shown, frame, _) = until_stopped(&seen, LIMIT);
    assert_eq!(frame, i64::from(shown.last().unwrap().index));
    assert!((20..45).contains(&frame), "{frame}");
}

/// ระดับของเสียงทดสอบในช่วง 50 ms ที่จบ ณ เวลานั้น วัดทุก 1 ms
type Levels = Receiver<(Instant, f64)>;

/// ดักเสียงที่ออกจากการ์ดเสียงจริง โดยจับเฉพาะความถี่ของเสียงทดสอบ เพลงที่เปิดอยู่จึงไม่รบกวน
fn capture() -> (cpal::Stream, Levels) {
    let device = cpal::default_host().default_output_device().unwrap();
    let config = device.default_output_config().unwrap().config();
    let (channels, rate) = (usize::from(config.channels), f64::from(config.sample_rate));
    let (out, levels) = channel();
    let step = std::f64::consts::TAU * PULSE_HZ / rate;
    let window = (rate * PULSE_SECONDS) as usize;
    let every = (rate / 1000.0) as u64;
    let mut history = std::collections::VecDeque::from(vec![(0.0, 0.0); window]);
    let (mut re, mut im, mut n) = (0.0, 0.0, 0_u64);
    let callback = move |data: &[f32], info: &cpal::InputCallbackInfo| {
        let time = info.timestamp();
        let age = time.callback.checked_duration_since(time.capture);
        let start = Instant::now().checked_sub(age.unwrap_or_default()).unwrap();
        for (i, frame) in data.chunks(channels).enumerate() {
            let (sin, cos) = (step * (n % rate as u64) as f64).sin_cos();
            n += 1;
            let new = (f64::from(frame[0]) * cos, f64::from(frame[0]) * sin);
            let old = history.pop_front().unwrap();
            history.push_back(new);
            (re, im) = (re + new.0 - old.0, im + new.1 - old.1);
            if n.is_multiple_of(every) {
                let at = start + Duration::from_secs_f64(i as f64 / rate);
                let _ = out.send((at, re.hypot(im) * 2.0 / window as f64));
            }
        }
    };
    let on_error = |e| println!("capture: {e}");
    let stream = device.build_input_stream(config, callback, on_error, None);
    let stream = stream.unwrap();
    stream.play().unwrap();
    (stream, levels)
}

/// เล่นจนจบ คืนเวลาที่เสียงมาหลังภาพ (ms) ของทุกต้นวินาที
fn sound_after_picture(clip: usize, copies: usize, delay: Duration) -> Vec<f64> {
    let h = timeline(&numbered(clip as u32), copies);
    let (_stream, levels) = capture();
    let (player, seen) = player(h.current());
    player.set_audio_delay(delay);
    player.play(0, 1);
    let (shown, end, stats) = until_stopped(&seen, LIMIT);
    let levels: Vec<(Instant, f64)> = levels.try_iter().collect();
    assert_eq!(end, (copies * clip) as i64 * FPS);
    assert_eq!(stats.gaps, 0);

    let mut offsets = Vec::new();
    for s in &shown {
        let index = i64::from(s.index);
        assert_eq!(i64::from(s.content), index % (clip as i64 * FPS));
        if index % FPS == 0 {
            // เสียงเต็มหน้าต่างพอดีเมื่อจังหวะจบ เวลาเริ่มจึงอยู่ก่อนจุดสูงสุดเท่าความยาวของจังหวะ
            let from = levels.partition_point(|(at, _)| *at + Duration::from_millis(200) < s.at);
            let to = levels.partition_point(|(at, _)| *at < s.at + Duration::from_millis(400));
            let loudest = levels[from..to].iter().max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((at, level)) = loudest.filter(|(_, level)| *level > 0.002) {
                let end = match at.checked_duration_since(s.at) {
                    Some(after) => after.as_secs_f64(),
                    None => -(s.at - *at).as_secs_f64(),
                };
                assert!(*level < 0.02, "another sound covers the test tone");
                offsets.push((end - PULSE_SECONDS) * 1000.0);
            }
        }
    }
    println!(
        "{} pictures, {} pulses, {stats:?}",
        shown.len(),
        offsets.len()
    );
    assert!(offsets.len() * 100 >= copies * clip * 90, "too few pulses");
    offsets
}

/// ดักเสียงที่ออกจากการ์ดเสียงจริง แล้วเทียบเวลากับภาพ
/// `VE_SYNC_SECONDS=600 cargo test -p ve-playback --release -- --ignored --nocapture`
#[test]
#[ignore = "needs a quiet computer with an audio device"]
fn picture_and_sound_stay_together() {
    let _guard = alone();
    let seconds = std::env::var("VE_SYNC_SECONDS").map_or(40, |s| s.parse::<usize>().unwrap());
    let clip = 20;
    let mean = |part: &[f64]| part.iter().sum::<f64>() / part.len() as f64;

    let hidden = mean(&sound_after_picture(clip, 1, Duration::ZERO)).max(0.0);
    println!("delay Windows does not report: {hidden:.1} ms");
    let delay = Duration::from_secs_f64(hidden / 1000.0);
    let offsets = sound_after_picture(clip, seconds.div_ceil(clip), delay);
    let min = offsets.iter().copied().fold(f64::MAX, f64::min);
    let max = offsets.iter().copied().fold(f64::MIN, f64::max);
    let tenth = offsets.len().div_ceil(10);
    let first = mean(&offsets[..tenth]);
    let last = mean(&offsets[offsets.len() - tenth..]);
    println!("sound minus picture: {min:.1} to {max:.1} ms; start {first:.1}, end {last:.1}");
    assert!(min > -33.3 && max < 33.3);
}

#[test]
fn playing_at_double_speed_takes_half_the_time() {
    let _guard = alone();
    let (player, seen) = player(timeline(&numbered(4), 1).current());
    player.set_speed(200);
    let started = Instant::now();
    player.play(0, 3);
    let (shown, frame, _) = until_stopped(&seen, LIMIT);
    let took = shown.last().unwrap().at - shown[0].at;
    println!("120 frames at 200% in {took:?}, {} shown", shown.len());
    assert_eq!(frame, 120);
    // 4 วินาทีของ Timeline ที่ความเร็วสองเท่าคือราว 2 วินาที
    assert!((1.7..2.4).contains(&took.as_secs_f64()), "{took:?}");
    assert!(shown.iter().all(|s| s.content == s.index));
    assert!(started.elapsed() < LIMIT);
}

#[test]
fn mixer_changes_are_heard_without_stopping() {
    let _guard = alone();
    let mut h = timeline(&numbered(4), 1);
    let (player, seen) = player(h.current());
    let sound = h.current().tracks[1].id;
    player.play(0, 1);
    let mut shown = Vec::new();
    let mut quiet = 0;
    let mut loudest = [0.0_f32; 2];
    let stats = loop {
        match seen.recv_timeout(LIMIT).unwrap() {
            Seen::Shown(s) => {
                if s.index >= 60 && shown.last().is_some_and(|last| *last < 60) {
                    // เบาลง 40 dB และเพิ่ม Filter ระหว่างเล่น
                    edit(
                        &mut h,
                        T::SetMix {
                            track: Some(sound),
                            gain_db: Some(-40.0),
                            input_db: None,
                            pan: None,
                        },
                    );
                    edit(
                        &mut h,
                        T::AddFilter {
                            track: None,
                            kind: FilterKind::Equalizer,
                        },
                    );
                    player.set_project(Some(h.current()));
                }
                shown.push(s.index);
            }
            Seen::Levels(levels) => {
                let [track, master] = [levels[0][0], levels[1][0]];
                assert!((track - master).abs() < 0.0005, "{levels:?}");
                match shown.last() {
                    // จังหวะที่สองและที่สามมาก่อนปรับ
                    Some(30..=58) => loudest[0] = loudest[0].max(track),
                    // ปรับแล้วได้ยินภายใน 0.15 วินาที
                    Some(66..) => {
                        quiet += 1;
                        loudest[1] = loudest[1].max(track);
                    }
                    _ => {}
                }
            }
            Seen::State {
                playing: false,
                stats,
                ..
            } if shown.len() > 1 => break stats,
            Seen::State { .. } => {}
        }
    };
    println!("{loudest:?}, {quiet} readings after the change, {stats:?}");
    assert!((loudest[0] - 0.004).abs() < 0.0005 && loudest[1] < 0.0001 && loudest[1] > 0.0);
    assert!(
        (20..=70).contains(&quiet),
        "{quiet} readings in two seconds"
    );
    // ไม่ได้เริ่มเล่นใหม่
    assert!(shown.is_sorted() && stats.gaps == 0 && stats.shown as usize + 1 >= shown.len());
}

/// เกณฑ์ของ M9: Filter ครบ 12 ชนิดบน 4 track เล่นได้โดยเสียงไม่ขาด
#[test]
fn every_filter_on_four_tracks_plays_without_gaps() {
    let _guard = alone();
    let mut h = timeline(&numbered(8), 1);
    let source = h.current().tracks[1].clips[0].clone();
    for _ in 0..3 {
        edit(
            &mut h,
            T::AddTrack {
                kind: TrackKind::Audio,
            },
        );
    }
    let sound: Vec<_> = h.current().tracks[1..].iter().map(|t| t.id).collect();
    let items = sound[1..].iter().map(|track| PasteItem {
        track: *track,
        media: source.media_id,
        sound: 0,
        text: None,
        offset: 0,
        duration: source.duration,
        source_in: source.source_in,
        speed: source.speed,
        link: None,
        transform: Default::default(),
        effects: Vec::new(),
        transitions: Default::default(),
        volume: ve_core::timeline::full_volume(),
    });
    edit(
        &mut h,
        T::Paste {
            items: items.collect(),
            at: 0,
            insert: false,
        },
    );
    for track in sound {
        let filters = FilterKind::ALL.map(Filter::new).to_vec();
        edit(
            &mut h,
            T::ApplyFilters {
                track: Some(track),
                filters,
                replace: true,
            },
        );
    }
    let project = h.current();
    assert_eq!(
        project.tracks.iter().filter(|t| t.clips.len() == 1).count(),
        5
    );
    let (player, seen) = player(project);
    for from in [0, 100] {
        let started = Instant::now();
        player.play(from, 1);
        let (shown, _, stats) = until_stopped(&seen, LIMIT);
        println!(
            "from {from}: {stats:?}, first frame after {:?}",
            shown[0].at - started
        );
        assert_eq!(stats.gaps, 0, "sound was interrupted");
        assert!(stats.skipped <= 2, "{stats:?}");
    }
}
