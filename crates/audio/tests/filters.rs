//! Filter ทุกตัวเทียบกับสัญญาณที่รู้คำตอบ
#![allow(clippy::unwrap_used)]

use std::f64::consts::{PI, TAU};
use ve_audio::{Dsp, build};
use ve_core::audio::{Filter, FilterKind as K};

const RATE: u32 = 48_000;

fn dsp(kind: K, values: &[(&str, f64)]) -> Box<dyn Dsp> {
    build(&Filter::with(kind, values), RATE)
}

fn run(dsp: &mut dyn Dsp, input: impl Iterator<Item = f64>) -> Vec<f32> {
    let mut samples: Vec<f32> = input.flat_map(|s| [s as f32; 2]).collect();
    dsp.process(&mut samples);
    samples.chunks(2).map(|f| f[0]).collect()
}

fn sine(frequency: f64, db: f64, seconds: f64) -> impl Iterator<Item = f64> {
    let peak = 10f64.powf(db / 20.0);
    let count = (seconds * f64::from(RATE)) as usize;
    (0..count).map(move |i| peak * (TAU * frequency * i as f64 / f64::from(RATE)).sin())
}

/// ความแรงของความถี่หนึ่งเป็น dB (Goertzel) เทียบกับคลื่นที่ยอดเป็น 1
fn level(samples: &[f32], frequency: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    // จำนวนรอบเต็ม จึงไม่มีผลจากขอบ
    let cycles = (samples.len() as f64 * frequency / f64::from(RATE)).floor();
    let count = (cycles * f64::from(RATE) / frequency).round() as usize;
    for (i, s) in samples[samples.len() - count..].iter().enumerate() {
        let (sin, cos) = (TAU * frequency * i as f64 / f64::from(RATE)).sin_cos();
        re += f64::from(*s) * cos;
        im += f64::from(*s) * sin;
    }
    20.0 * (re.hypot(im) * 2.0 / count as f64).max(1e-12).log10()
}

/// ผลของ Filter ที่ความถี่หนึ่งเมื่อเสียงนิ่งแล้ว
fn response(kind: K, values: &[(&str, f64)], frequency: f64) -> f64 {
    let out = run(&mut *dsp(kind, values), sine(frequency, -20.0, 1.0));
    let heard = level(&out[out.len() / 2..], frequency) + 20.0;
    // กราฟบนหน้าจอต้องตรงกับเสียงจริง
    let drawn = ve_audio::response(&Filter::with(kind, values), RATE, &[frequency])[0];
    assert!(
        (heard - drawn).abs() < 0.05 || heard < -70.0,
        "{frequency}: {heard} drawn {drawn}"
    );
    heard
}

const FREQUENCIES: [f64; 11] = [
    30.0, 60.0, 120.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 12_000.0, 18_000.0,
];

/// ความถี่แบบแอนะล็อกที่เทียบเท่า ตามการแปลง bilinear
fn warped(frequency: f64) -> f64 {
    (PI * frequency / f64::from(RATE)).tan()
}

#[test]
fn passes_match_the_butterworth_formula() {
    for (kind, cut) in [
        (K::HighPass, 80.0),
        (K::HighPass, 1000.0),
        (K::LowPass, 700.0),
        (K::LowPass, 12_000.0),
    ] {
        for (slope, order) in [(0.0, 2), (1.0, 4)] {
            for f in FREQUENCIES {
                let ratio = if kind == K::HighPass {
                    warped(cut) / warped(f)
                } else {
                    warped(f) / warped(cut)
                };
                let expected = -10.0 * (1.0 + ratio.powi(2 * order)).log10();
                if expected < -70.0 {
                    continue;
                }
                let got = response(kind, &[("frequency", cut), ("slope", slope)], f);
                assert!(
                    (got - expected).abs() < 0.05,
                    "{kind:?} {cut} order {order} at {f}: {got} not {expected}"
                );
            }
            let at_cut = response(kind, &[("frequency", cut), ("slope", slope)], cut);
            assert!((at_cut + 3.01).abs() < 0.05, "{at_cut}");
        }
    }
}

/// ขนาดของ (n0 + n1 s + n2 s²)/(d0 + d1 s + d2 s²) ที่ s = jw เป็น dB
fn analog(n: [f64; 3], d: [f64; 3], w: f64) -> f64 {
    let size = |c: [f64; 3]| (c[0] - c[2] * w * w).hypot(c[1] * w);
    20.0 * (size(n) / size(d)).log10()
}

#[test]
fn the_equalizer_matches_its_analog_prototype() {
    let (low, mid, high) = ((150.0, 6.0, 0.7), (1000.0, -9.0, 2.0), (6000.0, 5.0, 0.9));
    let values = [
        ("lowFrequency", low.0),
        ("lowGain", low.1),
        ("lowQ", low.2),
        ("midFrequency", mid.0),
        ("midGain", mid.1),
        ("midQ", mid.2),
        ("highFrequency", high.0),
        ("highGain", high.1),
        ("highQ", high.2),
    ];
    for f in FREQUENCIES {
        let w = |center: f64| warped(f) / warped(center);
        let a = |db: f64| 10f64.powf(db / 40.0);
        let (l, m, h) = (a(low.1), a(mid.1), a(high.1));
        let shelf = |g: f64, q: f64| g.sqrt() / q;
        let expected = analog(
            [l * l, l * shelf(l, low.2), l],
            [1.0, shelf(l, low.2), l],
            w(low.0),
        ) + analog(
            [1.0, m / mid.2, 1.0],
            [1.0, 1.0 / (m * mid.2), 1.0],
            w(mid.0),
        ) + analog(
            [h, h * shelf(h, high.2), h * h],
            [h, shelf(h, high.2), 1.0],
            w(high.0),
        );
        let got = response(K::Equalizer, &values, f);
        assert!(
            (got - expected).abs() < 0.05,
            "{f} Hz: {got} not {expected}"
        );
    }
    // ไม่ปรับอะไรเลยต้องไม่เปลี่ยนเสียง
    for f in FREQUENCIES {
        assert!(response(K::Equalizer, &[], f).abs() < 0.001);
    }
    // ยอดของช่วงกลางเท่ากับที่ตั้งพอดี
    let peak = response(
        K::Equalizer,
        &[("midGain", 12.0), ("midFrequency", 2500.0)],
        2500.0,
    );
    assert!((peak - 12.0).abs() < 0.01, "{peak}");
}

#[test]
fn the_compressor_follows_its_curve_and_times() {
    let values = [
        ("threshold", -20.0),
        ("ratio", 4.0),
        ("makeup", 3.0),
        ("knee", 6.0),
        ("attack", 20.0),
        ("release", 100.0),
    ];
    for db in [-40.0, -26.0, -23.0, -20.0, -17.0, -10.0, 0.0] {
        let out = run(&mut *dsp(K::Compressor, &values), sine(1000.0, db, 2.0));
        let over = db + 20.0;
        let cut = if over <= -3.0 {
            0.0
        } else if over < 3.0 {
            0.75 * (over + 3.0_f64).powi(2) / 12.0
        } else {
            0.75 * over
        };
        let got = level(&out[out.len() / 2..], 1000.0);
        assert!((got - (db - cut + 3.0)).abs() < 0.05, "{db}: {got}");
    }
    // เสียงคงที่ที่เกิน 20 dB ถูกลด 15 dB: เมื่อครบเวลา Attack ต้องลดไปแล้ว 63%
    let mut comp = dsp(
        K::Compressor,
        &[
            ("threshold", -20.0),
            ("ratio", 4.0),
            ("knee", 0.0),
            ("attack", 20.0),
            ("release", 100.0),
        ],
    );
    let steps = std::iter::repeat_n(1.0, 48_000).chain(std::iter::repeat_n(0.001, 48_000));
    let out = run(&mut *comp, steps);
    let change = |i: usize, input: f64| 20.0 * (f64::from(out[i]) / input).log10();
    assert!(
        (change(959, 1.0) + 15.0 * 0.632).abs() < 0.1,
        "{}",
        change(959, 1.0)
    );
    assert!((change(47_000, 1.0) + 15.0).abs() < 0.01);
    // หลังเสียงเบาลง ตัววัดค้างยอดไว้ 10 ms แล้วจึงคลายตาม Release
    let after = 48_000 + 480 + 4800 - 1;
    assert!(
        (change(after, 0.001) + 15.0 * 0.368).abs() < 0.1,
        "{}",
        change(after, 0.001)
    );
}

fn noise(seed: u64) -> impl FnMut() -> f64 {
    let mut s = seed;
    move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f64 / (1_u64 << 52) as f64 - 1.0
    }
}

#[test]
fn the_limiter_never_passes_its_ceiling_and_leaves_quiet_sound_alone() {
    let mut random = noise(7);
    for (ceiling, release) in [(-1.0, 100.0), (-6.0, 1.0), (0.0, 1000.0), (-24.0, 30.0)] {
        let top = 10f64.powf(ceiling / 20.0) as f32;
        let mut limiter = dsp(K::Limiter, &[("ceiling", ceiling), ("release", release)]);
        // เสียงดังเกินสุ่มทั้งความดังและจังหวะ มียอดแหลมเดี่ยว ๆ ปนด้วย
        let input: Vec<f64> = (0..480_000)
            .map(|i| match i % 5000 {
                0..2000 => random() * 8.0,
                2000..4000 => random() * 0.02,
                4500 => -30.0,
                _ => 0.0,
            })
            .collect();
        let out = run(&mut *limiter, input.iter().copied());
        let loudest = out.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!(loudest <= top, "{ceiling}: {loudest} above {top}");
        assert!(loudest > top * 0.9, "{ceiling}: only {loudest}");
    }
    let mut limiter = dsp(K::Limiter, &[]);
    let late = limiter.latency();
    let input: Vec<f64> = sine(440.0, -3.0, 0.5).collect();
    let out = run(&mut *limiter, input.iter().copied());
    assert!(out[late..].iter().zip(&input).all(|(o, i)| *o == *i as f32));
}

#[test]
fn the_gate_closes_on_quiet_sound_and_holds() {
    let values = [
        ("threshold", -40.0),
        ("hysteresis", 6.0),
        ("reduction", 60.0),
        ("hold", 100.0),
        ("release", 20.0),
        ("attack", 1.0),
    ];
    let settled = |db: f64| {
        let out = run(&mut *dsp(K::NoiseGate, &values), sine(1000.0, db, 1.0));
        level(&out[24_000..], 1000.0) - db
    };
    assert!(settled(-30.0).abs() < 0.01);
    assert!(
        (settled(-43.0) + 60.0).abs() < 0.1,
        "between the two levels it must not open"
    );
    // เปิดแล้วเบาลงมาอยู่ระหว่างสองเกณฑ์ ยังเปิดอยู่ แต่ถ้าเบากว่านั้นจะปิดหลัง Hold
    let input = sine(1000.0, -30.0, 0.5)
        .chain(sine(1000.0, -43.0, 0.5))
        .chain(sine(1000.0, -50.0, 0.5));
    let out = run(&mut *dsp(K::NoiseGate, &values), input);
    assert!((level(&out[36_000..48_000], 1000.0) + 43.0).abs() < 0.1);
    assert!(
        (level(&out[48_000..48_000 + 4800], 1000.0) + 50.0).abs() < 0.1,
        "held"
    );
    assert!(
        (level(&out[66_000..], 1000.0) + 110.0).abs() < 0.5,
        "closed"
    );
}

#[test]
fn the_expander_lowers_only_what_is_below() {
    let values = [("threshold", -30.0), ("ratio", 3.0), ("range", 20.0)];
    for (db, expected) in [
        (-20.0, 0.0),
        (-30.0, 0.0),
        (-35.0, -10.0),
        (-38.0, -16.0),
        (-50.0, -20.0),
    ] {
        let out = run(&mut *dsp(K::Expander, &values), sine(1000.0, db, 3.0));
        let got = level(&out[out.len() / 2..], 1000.0) - db;
        assert!((got - expected).abs() < 0.05, "{db}: {got} not {expected}");
    }
}

#[test]
fn the_de_esser_lowers_only_loud_high_sound() {
    let values = [
        ("frequency", 5000.0),
        ("threshold", -30.0),
        ("reduction", 10.0),
    ];
    let change = |f: f64, db: f64| {
        let out = run(&mut *dsp(K::DeEsser, &values), sine(f, db, 1.0));
        level(&out[24_000..], f) - db
    };
    assert!(
        (change(12_000.0, -10.0) + 10.0).abs() < 0.5,
        "{}",
        change(12_000.0, -10.0)
    );
    assert!(change(12_000.0, -40.0).abs() < 0.01);
    assert!(change(300.0, -6.0).abs() < 0.05, "{}", change(300.0, -6.0));
}

#[test]
fn gain_and_delay_are_exact() {
    let out = run(
        &mut *dsp(K::Gain, &[("gain", 6.0)]),
        sine(100.0, -12.0, 0.1),
    );
    let input: Vec<f64> = sine(100.0, -12.0, 0.1).collect();
    assert!(
        out.iter()
            .zip(&input)
            .all(|(o, i)| (f64::from(*o) - i * 1.995_262_3).abs() < 1e-6)
    );

    let click = || std::iter::once(1.0).chain(std::iter::repeat_n(0.0, 48_000));
    let values = [("time", 100.0), ("feedback", 50.0), ("mix", 50.0)];
    let out = run(&mut *dsp(K::Delay, &values), click());
    for (i, s) in out.iter().enumerate() {
        let expected = if i % 4800 == 0 {
            if i == 0 {
                1.0
            } else {
                0.5_f32.powi(i as i32 / 4800 - 1)
            }
        } else {
            0.0
        };
        assert!((s - expected).abs() < 1e-6, "{i}: {s}");
    }
    // สลับซ้ายขวา: ครั้งแรกซ้าย ครั้งที่สองขวา
    let mut both: Vec<f32> = click().flat_map(|s| [s as f32; 2]).collect();
    dsp(
        K::Delay,
        &[
            ("time", 100.0),
            ("feedback", 50.0),
            ("mix", 50.0),
            ("mode", 1.0),
        ],
    )
    .process(&mut both);
    let heard = |i: usize| [both[i * 2], both[i * 2 + 1]];
    assert_eq!(
        (heard(4800), heard(9600), heard(14_400)),
        ([1.0, 0.0], [0.0, 1.0], [0.5, 0.0])
    );
}

#[test]
fn reverb_fades_away_and_larger_rooms_last_longer() {
    let tail = |size: f64| {
        let click = std::iter::once(1.0).chain(std::iter::repeat_n(0.0, 48_000 * 6));
        let out = run(
            &mut *dsp(
                K::Reverb,
                &[("mix", 100.0), ("size", size), ("damping", 0.0)],
            ),
            click,
        );
        let energy = |from: usize| {
            out[from..from + 4800]
                .iter()
                .map(|s| f64::from(*s).powi(2))
                .sum::<f64>()
        };
        // เสียงก้องเริ่มหลัง Pre-delay และไม่มีเสียงเดิมเหลือเมื่อผสม 100%
        assert!(out[..480].iter().all(|s| *s == 0.0));
        let start = energy(4800);
        (0..58)
            .find(|i| energy(4800 * (i + 1)) < start * 1e-6)
            .unwrap() as f64
            / 10.0
    };
    let (small, large) = (tail(0.0), tail(100.0));
    println!("reverb -60 dB after {small} s and {large} s");
    assert!(small > 0.3 && small < 1.5 && large > 3.0 * small && large < 5.8);
    let dry: Vec<f64> = sine(500.0, -10.0, 0.2).collect();
    let out = run(&mut *dsp(K::Reverb, &[("mix", 0.0)]), dry.iter().copied());
    assert!(out.iter().zip(&dry).all(|(o, i)| *o == *i as f32));
}

/// พลังงานเฉลี่ยเป็น dB
fn rms(samples: &[f32]) -> f64 {
    let sum: f64 = samples.iter().map(|s| f64::from(*s).powi(2)).sum();
    10.0 * (sum / samples.len() as f64).max(1e-15).log10()
}

#[test]
fn suppression_removes_steady_noise() {
    // เสียงแบบห้องหรือพัดลม คือซ่าที่ทุ้มกว่าเสียงแหลม RNNoise ลดเสียงซ่าขาวล้วนได้ไม่แน่นอน
    for rate in [48_000, 44_100] {
        let mut random = noise(3);
        let mut low = 0.0;
        let room = |_| {
            let white = random();
            low += (white - low) * 0.05;
            (low * 4.0 + white * 0.1) * 0.05
        };
        let input: Vec<f64> = (0..rate as usize * 4).map(room).collect();
        let reduced = |amount: f64| {
            let mut dsp = build(
                &Filter::with(K::NoiseSuppression, &[("amount", amount)]),
                rate,
            );
            let out = run(&mut *dsp, input.iter().copied());
            rms(&out[out.len() / 2..]) - rms(&input.iter().map(|s| *s as f32).collect::<Vec<_>>())
        };
        let (full, half, none) = (reduced(100.0), reduced(50.0), reduced(0.0));
        println!("{rate}: {full:.1} dB, half {half:.1} dB");
        assert!(full < -20.0 && none.abs() < 0.2, "{full} {none}");
        // เหลือเสียงเดิมครึ่งหนึ่งคือ -6 dB
        assert!((half + 6.0).abs() < 0.5, "{half}");
    }
}

/// ปรับทุกค่าให้มีผลจริง
fn busy(kind: K) -> Filter {
    let preset = kind.spec().presets.swap_remove(0);
    Filter::with(kind, &preset.values)
}

#[test]
fn block_size_and_sample_rate_never_break_a_filter() {
    for kind in K::ALL {
        let mut random = noise(11);
        let input: Vec<f32> = (0..96_000)
            .map(|i| (random() * if i % 20_000 < 9000 { 0.8 } else { 0.004 }) as f32)
            .collect();
        for rate in [48_000, 44_100, 96_000, 22_050] {
            let mut whole = input.clone();
            build(&busy(kind), rate).process(&mut whole);
            assert!(
                whole.iter().all(|s| s.is_finite() && s.abs() < 20.0),
                "{kind:?} {rate}"
            );
            let mut parts = input.clone();
            let mut dsp = build(&busy(kind), rate);
            let mut rest = &mut parts[..];
            for size in [2, 6, 480, 1024, 2046, 34].into_iter().cycle() {
                if rest.is_empty() {
                    break;
                }
                let (now, later) = rest.split_at_mut(size.min(rest.len()));
                dsp.process(now);
                rest = later;
            }
            assert!(
                whole == parts,
                "{kind:?} at {rate} depends on the block size"
            );
        }
        // เงียบแล้วต้องเงียบลงจริง ไม่ค้างหรือดังขึ้นเอง
        let mut dsp = build(&busy(kind), 48_000);
        dsp.process(&mut input.clone());
        let mut silence = vec![0.0; 48_000 * 2 * 8];
        dsp.process(&mut silence);
        assert!(
            rms(&silence[48_000 * 14..]) < -80.0,
            "{kind:?} {}",
            rms(&silence[48_000 * 14..])
        );
    }
}
