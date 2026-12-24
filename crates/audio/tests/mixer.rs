//! ลำดับการผสม การชดเชยเวลา และการปรับระหว่างเล่น
#![allow(clippy::unwrap_used)]

use std::f64::consts::TAU;
use ve_audio::{Levels, Mixer, same_sources};
use ve_core::audio::{Filter, FilterKind as K, chain_presets};
use ve_core::media::FrameRate;
use ve_core::timeline::{Track, TrackKind};
use ve_core::{Project, Settings};

const RATE: u32 = 48_000;

fn project(tracks: usize) -> Project {
    let settings = Settings {
        width: 1920,
        height: 1080,
        frame_rate: FrameRate { num: 30, den: 1 },
        sample_rate: RATE,
    };
    let mut p = Project::new("t".into(), settings).unwrap();
    p.tracks = (0..tracks)
        .map(|n| Track::new(&format!("{n}"), TrackKind::Audio))
        .collect();
    p.tracks.insert(0, Track::new("ภาพ", TrackKind::Visual));
    p
}

type Source = fn(usize, i64) -> [f32; 2];

struct Player {
    mixer: Mixer,
    at: Vec<i64>,
    source: Source,
    levels: Levels,
}

impl Player {
    fn new(p: &Project, from: i64, source: Source) -> Self {
        let mixer = Mixer::new(p, RATE);
        let plan = mixer.plan(from);
        let mut new = Self {
            mixer,
            at: plan.starts,
            source,
            levels: Levels::default(),
        };
        let mut left = plan.discard;
        while left > 0 {
            let size = left.min(1024);
            new.read(size);
            left -= size;
        }
        new
    }

    fn read(&mut self, frames: usize) -> Vec<f32> {
        let mut input = Vec::new();
        for (track, at) in self.at.iter_mut().enumerate() {
            for i in *at..*at + frames as i64 {
                input.extend(if i < 0 {
                    [0.0; 2]
                } else {
                    (self.source)(track, i)
                });
            }
            *at += frames as i64;
        }
        let mut out = vec![0.0; frames * 2];
        self.mixer.process(&mut input, &mut out, &mut self.levels);
        out
    }
}

fn tone(track: usize, i: i64) -> [f32; 2] {
    let f = 200.0 * (track + 1) as f64;
    [(0.2 * (TAU * f * i as f64 / f64::from(RATE)).sin()) as f32; 2]
}

#[test]
fn without_any_setting_the_mix_is_the_plain_sum() {
    let p = project(3);
    let out = Player::new(&p, 777, tone).read(5000);
    for (i, frame) in out.chunks(2).enumerate() {
        let expected = (0..3).fold(0.0, |sum, t| sum + tone(t, 777 + i as i64)[0]);
        assert_eq!(frame, [expected; 2]);
    }
}

#[test]
fn volume_pan_mute_solo_and_master() {
    let level = |change: fn(&mut Project)| {
        let mut p = project(2);
        change(&mut p);
        let mut player = Player::new(&p, 0, |t, _| if t == 0 { [0.5, 0.25] } else { [0.1; 2] });
        let out = player.read(10);
        assert!(out.chunks(2).all(|f| f == [out[0], out[1]]));
        assert_eq!(player.levels.master, [out[0], out[1]]);
        (out[0], out[1], player.levels.tracks.clone())
    };
    let near = |(l, r, _): (f32, f32, _), (a, b): (f32, f32)| {
        assert!(
            (l - a).abs() < 1e-5 && (r - b).abs() < 1e-5,
            "{l} {r} not {a} {b}"
        );
    };
    near(level(|_| ()), (0.6, 0.35));
    near(level(|p| p.tracks[1].pan = -100.0), (0.6, 0.1));
    near(level(|p| p.tracks[1].pan = 50.0), (0.35, 0.35));
    near(level(|p| p.tracks[1].gain_db = -60.0), (0.1, 0.1));
    near(level(|p| p.tracks[1].input_db = 6.0206), (1.1, 0.6));
    near(level(|p| p.tracks[2].muted = true), (0.5, 0.25));
    near(level(|p| p.tracks[2].solo = true), (0.1, 0.1));
    near(level(|p| p.master.gain_db = -6.0206), (0.3, 0.175));
    let levels = level(|p| p.tracks[1].pan = -50.0).2;
    assert_eq!(levels, [[0.5, 0.125], [0.1; 2]]);
    // Gain ก่อน Filter ทำให้เสียงถึง Threshold ส่วนระดับเสียงของ track ไม่เกี่ยว
    let pressed = |input: f32, gain: f32| {
        let mut p = project(1);
        p.tracks[1].input_db = input;
        p.tracks[1].gain_db = gain;
        p.tracks[1].filters = vec![Filter::with(K::Limiter, &[("ceiling", -12.0)])];
        Player::new(&p, 0, |_, _| [0.1; 2]).read(4800)[9000]
    };
    assert!((pressed(20.0, 0.0) - 0.2512).abs() < 0.001);
    assert!((pressed(0.0, 12.0) - 0.398).abs() < 0.001);
}

#[test]
fn filters_that_delay_sound_do_not_move_it() {
    // ทุก track มียอดแหลมที่ตำแหน่งเดียวกัน แต่มี Filter ที่หน่วงไม่เท่ากัน
    let mut p = project(3);
    p.tracks[1].filters = vec![Filter::new(K::Limiter), Filter::new(K::Limiter)];
    p.tracks[2].filters = vec![Filter::with(K::NoiseSuppression, &[("amount", 0.0)])];
    p.master.filters = vec![Filter::with(K::Limiter, &[("ceiling", 0.0)])];
    let click = |_: usize, i: i64| [if i == 30_000 { 0.25 } else { 0.0 }; 2];
    for from in [0, 29_000, 30_000] {
        let out = Player::new(&p, from, click).read(2000 + 30_000 - from as usize);
        let heard: Vec<_> = out
            .chunks(2)
            .enumerate()
            .filter(|(_, f)| f[0].abs() > 1e-4)
            .collect();
        assert_eq!(
            heard,
            [(30_000 - from as usize, &[0.75, 0.75][..])],
            "from {from}"
        );
    }
}

fn all_filters() -> Vec<Filter> {
    // ลำดับที่คนใช้จริง: ลดเสียงรบกวนก่อน เสียงก้องและ Limiter อยู่ท้าย
    [
        (K::HighPass, &[][..]),
        (K::NoiseSuppression, &[]),
        (K::NoiseGate, &[("threshold", -60.0)]),
        (K::Expander, &[("threshold", -60.0)]),
        (K::Equalizer, &[("midGain", 3.0)]),
        (K::DeEsser, &[]),
        (K::Compressor, &[]),
        (K::Gain, &[("gain", 3.0)]),
        (K::LowPass, &[]),
        (K::Delay, &[]),
        (K::Reverb, &[]),
        (K::Limiter, &[]),
    ]
    .map(|(kind, values)| Filter::with(kind, values))
    .to_vec()
}

/// เสียงคล้ายพูด: ฮาร์มอนิกที่ดังเบาเป็นจังหวะ
fn voice(track: usize, i: i64) -> [f32; 2] {
    let t = i as f64 / f64::from(RATE);
    let base = 110.0 + 25.0 * track as f64;
    let loud = (TAU * 2.3 * t).sin().max(0.0);
    let sum: f64 = (1..12)
        .map(|k| (TAU * base * f64::from(k) * t).sin() / f64::from(k))
        .sum();
    [(sum * loud * 0.15) as f32, (sum * loud * 0.12) as f32]
}

#[test]
fn starting_in_the_middle_sounds_like_playing_from_the_start() {
    for f in all_filters() {
        let mut p = project(1);
        p.tracks[1].filters = vec![f.clone()];
        let whole = Player::new(&p, 0, voice).read(48_000 * 9);
        let from = 48_000 * 7 + 1601;
        let part = Player::new(&p, from, voice).read(48_000);
        let worst = part
            .iter()
            .zip(&whole[from as usize * 2..])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        let db = 20.0 * worst.max(1e-9).log10();
        println!("{:?} {db:.1} dB", f.kind);
        // ตัวลดเสียงรบกวนเรียนรู้เสียงต่อเนื่องนานกว่าช่วงที่ประมวลผลล่วงหน้า จึงต่างได้เล็กน้อย
        let most = if f.kind == K::NoiseSuppression {
            -30.0
        } else {
            -80.0
        };
        assert!(db < most, "{:?} {db}", f.kind);
    }
    let mut p = project(2);
    p.tracks[1].filters = all_filters();
    p.tracks[2].filters = chain_presets().swap_remove(0).filters;
    let whole = Player::new(&p, 0, voice).read(48_000 * 9);
    // เริ่มภายในช่วงที่ต้องประมวลผลล่วงหน้า ได้ตรงกันทุก sample
    let from = 48_000 * 2 + 123;
    assert!(Player::new(&p, from, voice).read(48_000) == whole[from as usize * 2..][..96_000]);
    let from = 48_000 * 7 + 1601;
    let part = Player::new(&p, from, voice).read(48_000);
    let pairs = part.iter().zip(&whole[from as usize * 2..]);
    let worst = pairs.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    println!("largest difference {:.1} dB", 20.0 * worst.log10());
    assert!(worst < 0.01, "{worst}");
}

#[test]
fn live_changes_make_no_click() {
    // คลื่น 100 Hz เปลี่ยนไม่เกินเท่านี้ต่อ sample เสียงแกรกคือกระโดดเกินกว่านั้นมาก
    let slow =
        |_: usize, i: i64| [(0.5 * (TAU * 100.0 * i as f64 / f64::from(RATE)).sin()) as f32; 2];
    let mut p = project(2);
    let mut player = Player::new(&p, 0, slow);
    let mut out = player.read(3001);
    let changes: [fn(&mut Project); 8] = [
        |p| p.tracks[1].gain_db = -20.0,
        |p| p.tracks[2].muted = true,
        |p| p.tracks[1].pan = 80.0,
        |p| {
            p.tracks[1]
                .filters
                .push(Filter::with(K::Gain, &[("gain", 12.0)]))
        },
        |p| p.tracks[1].filters.push(Filter::new(K::Equalizer)),
        |p| p.tracks[1].filters.swap(0, 1),
        |p| p.tracks[1].filters.clear(),
        |p| p.tracks[2].muted = false,
    ];
    for change in changes {
        change(&mut p);
        assert!(player.mixer.update(&p));
        out.extend(player.read(3001));
    }
    let left: Vec<f32> = out.chunks(2).map(|f| f[1]).collect();
    let jump = left
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max);
    println!("largest step {jump}");
    assert!(jump < 0.02, "{jump}");
    // หลังไล่ค่าเสร็จต้องเท่ากับการเริ่มใหม่ด้วยค่านั้นพอดี
    let at = player.at[0];
    assert!(player.read(1000) == Player::new(&p, at, slow).read(1000));
    // Filter ที่หน่วงเสียงต้องเริ่มอ่านใหม่
    p.tracks[1].filters.push(Filter::new(K::Limiter));
    assert!(!player.mixer.update(&p));
    p.tracks[1].filters.clear();
    p.tracks.push(Track::new("x", TrackKind::Audio));
    assert!(!player.mixer.update(&p));
}

#[test]
fn only_mixer_settings_keep_the_decoded_sound() {
    let old = project(2);
    let mut new = old.clone();
    new.tracks[1].filters = all_filters();
    new.tracks[1].muted = true;
    new.master.gain_db = -3.0;
    assert!(same_sources(&old, &new));
    new.tracks[0].hidden = true;
    assert!(!same_sources(&old, &new));
}

#[test]
fn broken_samples_do_not_stay_in_the_filters() {
    let mut p = project(1);
    p.tracks[1].filters = all_filters();
    let source = |_: usize, i: i64| {
        [if i == 500 {
            f32::NAN
        } else if i == 900 {
            f32::INFINITY
        } else {
            0.1
        }; 2]
    };
    let out = Player::new(&p, 0, source).read(20_000);
    assert!(out.iter().all(|s| s.is_finite()));
}

/// เกณฑ์ของ M9: Filter ครบ 12 ชนิดบน 4 track ต้องเร็วกว่าการเล่นมาก
#[test]
fn twelve_filters_on_four_tracks_are_fast_enough() {
    let mut p = project(4);
    p.tracks[1..]
        .iter_mut()
        .for_each(|t| t.filters = all_filters());
    p.master.filters = vec![Filter::new(K::Limiter)];
    let mut player = Player::new(&p, 0, voice);
    let block: Vec<f32> = (0..4)
        .flat_map(|t| (0..480).flat_map(move |i| voice(t, i)))
        .collect();
    let mut times = Vec::new();
    let mut out = vec![0.0; 960];
    for _ in 0..1000 {
        let mut input = block.clone();
        let start = std::time::Instant::now();
        player
            .mixer
            .process(&mut input, &mut out, &mut player.levels);
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    let total: f64 = times.iter().sum();
    println!(
        "10 s of sound in {total:.0} ms; a 10 ms block takes {:.2} ms, worst {:.2} ms",
        times[500], times[999]
    );
    assert!(total < 5000.0, "{total} ms");
}
