//! Color บนการ์ดจอ: ค่าเริ่มต้นไม่เปลี่ยนภาพ แต่ละเครื่องมือทำในทิศที่บอก และซ้อนกันแล้วไม่เพิ่มแถบสี
#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use ve_render::{Compositor, Effect, EffectPass, Grade, Layer, Placement, Wheel, yuv420_len};

const W: u32 = 512;
const H: u32 = 16;

fn pass(grade: Grade, intensity: f32) -> EffectPass {
    EffectPass {
        effect: Effect::Grade(Arc::new(grade)),
        intensity,
    }
}

fn compose(yuv: &[u8], effects: Vec<EffectPass>, force: bool) -> Vec<u8> {
    let layer = Layer {
        yuv,
        alpha: None,
        width: W,
        height: H,
        placement: Placement::centered(W, H),
        opacity: 1.0,
        effects,
        seed: 0,
    };
    let mut compositor = Compositor::new();
    if force {
        compositor = compositor.force_gpu();
    }
    let mut out = Vec::new();
    compositor.compose(W, H, &[layer], &mut out).unwrap();
    out
}

/// ไล่เฉดเทาทุกระดับ 16 ถึง 235 จากซ้ายไปขวา
fn ramp() -> Vec<u8> {
    let mut yuv = vec![128; yuv420_len(W, H)];
    for (i, y) in yuv[..(W * H) as usize].iter_mut().enumerate() {
        *y = (16 + (i as u32 % W) * 219 / (W - 1)) as u8;
    }
    yuv
}

fn solid(rgb: [f32; 3]) -> Vec<u8> {
    let y = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
    let code = |v: f32, zero: f32, range: f32| (zero + range * v).round() as u8;
    let luma = (W * H) as usize;
    let mut yuv = vec![code(y, 16.0, 219.0); yuv420_len(W, H)];
    yuv[luma..luma * 5 / 4].fill(code((rgb[2] - y) / 1.8556, 128.0, 224.0));
    yuv[luma * 5 / 4..].fill(code((rgb[0] - y) / 1.5748, 128.0, 224.0));
    yuv
}

/// สีกลางภาพ 0 ถึง 1
fn centre(yuv: &[u8]) -> [f32; 3] {
    let luma = (W * H) as usize;
    let y = (f32::from(yuv[luma / 2 + W as usize / 2]) - 16.0) / 219.0;
    let at = (W * H / 8 + W / 4) as usize;
    let cb = (f32::from(yuv[luma + at]) - 128.0) / 224.0;
    let cr = (f32::from(yuv[luma * 5 / 4 + at]) - 128.0) / 224.0;
    [
        y + 1.5748 * cr,
        y - 0.1873 * cb - 0.4681 * cr,
        y + 1.8556 * cb,
    ]
}

fn graded(rgb: [f32; 3], grade: Grade) -> [f32; 3] {
    centre(&compose(&solid(rgb), vec![pass(grade, 1.0)], false))
}

fn row(yuv: &[u8]) -> &[u8] {
    &yuv[..W as usize]
}

fn levels(row: &[u8]) -> usize {
    row.iter().collect::<std::collections::HashSet<_>>().len()
}

fn curve(index: usize, f: impl Fn(f32) -> f32) -> Grade {
    let mut grade = Grade::default();
    grade.curves[index] = Some((0..256).map(|i| f(i as f32 / 255.0)).collect());
    grade
}

fn wheel(x: f32, y: f32, master: f32) -> Wheel {
    Wheel { x, y, master }
}

#[test]
fn defaults_change_nothing() {
    let picture = ramp();
    let neutral = Grade {
        vignette_size: 0.6,
        vignette_softness: 0.5,
        ..Grade::default()
    };
    assert_eq!(compose(&picture, vec![pass(neutral, 1.0)], false), picture);
    // เส้นตรงที่ส่งเข้าไปจริงผ่านการ์ดจอทั้งเส้นทาง
    for index in 0..4 {
        let out = compose(&picture, vec![pass(curve(index, |x| x), 1.0)], true);
        assert_eq!(out, picture, "identity curve {index}");
    }
    for index in 4..7 {
        let red = solid([0.7, 0.3, 0.2]);
        let out = compose(&red, vec![pass(curve(index, |_| 0.5), 1.0)], true);
        let worst = out.iter().zip(&red).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(worst <= Some(1), "flat hue curve {index}: {worst:?}");
    }
}

#[test]
fn every_tool_changes_the_picture_and_zero_intensity_does_not() {
    let skin = [0.65, 0.45, 0.35];
    let picture = solid(skin);
    let d = Grade::default;
    let mut balance = d();
    balance.balance[1][0] = 0.8;
    let tools: Vec<(&str, Grade)> = vec![
        (
            "exposure",
            Grade {
                exposure: 0.5,
                ..d()
            },
        ),
        (
            "brightness",
            Grade {
                brightness: 0.2,
                ..d()
            },
        ),
        (
            "contrast",
            Grade {
                contrast: 0.5,
                ..d()
            },
        ),
        (
            "saturation",
            Grade {
                saturation: -0.5,
                ..d()
            },
        ),
        (
            "temperature",
            Grade {
                temperature: 0.5,
                ..d()
            },
        ),
        ("tint", Grade { tint: 0.5, ..d() }),
        (
            "highlights",
            Grade {
                highlights: 0.8,
                ..d()
            },
        ),
        (
            "shadows",
            Grade {
                shadows: 0.8,
                ..d()
            },
        ),
        ("whites", Grade { whites: 0.8, ..d() }),
        ("blacks", Grade { blacks: 0.8, ..d() }),
        (
            "lift",
            Grade {
                lift: wheel(0.0, 0.0, 0.4),
                ..d()
            },
        ),
        (
            "gamma",
            Grade {
                gamma: wheel(0.4, 0.0, 0.0),
                ..d()
            },
        ),
        (
            "gain",
            Grade {
                gain: wheel(0.0, 0.4, 0.0),
                ..d()
            },
        ),
        (
            "offset",
            Grade {
                offset: wheel(0.0, 0.0, 0.2),
                ..d()
            },
        ),
        ("balance", balance),
        (
            "vignette",
            Grade {
                vignette: 1.0,
                vignette_softness: 0.3,
                ..d()
            },
        ),
        ("master curve", curve(0, |x| x * x)),
        ("red curve", curve(1, |x| x * x)),
        ("hue vs hue", curve(4, |_| 0.9)),
        ("hue vs saturation", curve(5, |_| 0.9)),
        ("hue vs luminance", curve(6, |_| 0.9)),
    ];
    for (name, grade) in tools {
        let out = compose(&picture, vec![pass(grade.clone(), 1.0)], false);
        let most = out.iter().zip(&picture).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(most >= Some(4), "{name}: {most:?}");
        let off = compose(&picture, vec![pass(grade, 0.0)], false);
        assert_eq!(off, picture, "{name} at 0");
    }
}

#[test]
fn tools_push_colour_the_way_their_names_say() {
    let d = Grade::default;
    let gray = [0.5; 3];
    // หนึ่ง stop คือแสงสองเท่า
    let [_, one_stop, _] = graded(
        [0.4; 3],
        Grade {
            exposure: 1.0,
            ..d()
        },
    );
    assert!((one_stop.powf(2.4) / 0.4f32.powf(2.4) - 2.0).abs() < 0.08);
    let warm = graded(
        gray,
        Grade {
            temperature: 0.5,
            ..d()
        },
    );
    assert!(warm[0] > warm[2] + 0.05, "{warm:?}");
    let magenta = graded(gray, Grade { tint: 0.5, ..d() });
    assert!(magenta[1] < magenta[0] - 0.03, "{magenta:?}");

    let change = |level: f32, grade: Grade| graded([level; 3], grade)[1] - level;
    for (name, bright, grade) in [
        (
            "highlights",
            true,
            Grade {
                highlights: 1.0,
                ..d()
            },
        ),
        (
            "shadows",
            false,
            Grade {
                shadows: 1.0,
                ..d()
            },
        ),
        ("whites", true, Grade { whites: 1.0, ..d() }),
        ("blacks", false, Grade { blacks: 1.0, ..d() }),
        (
            "gain",
            true,
            Grade {
                gain: wheel(0.0, 0.0, 0.3),
                ..d()
            },
        ),
        (
            "lift",
            false,
            Grade {
                lift: wheel(0.0, 0.0, 0.3),
                ..d()
            },
        ),
    ] {
        let (dark, light) = (change(0.2, grade.clone()), change(0.8, grade));
        let (more, less) = if bright { (light, dark) } else { (dark, light) };
        assert!(more > 0.02 && more > 1.5 * less, "{name}: {dark} {light}");
    }
    // วงล้อ: ขวาคือแดง ซ้ายล่างคือน้ำเงิน
    let red = graded(
        gray,
        Grade {
            offset: wheel(0.5, 0.0, 0.0),
            ..d()
        },
    );
    assert!(red[0] > red[1] + 0.05 && red[0] > red[2] + 0.05, "{red:?}");
    let blue = graded(
        gray,
        Grade {
            offset: wheel(-0.25, -0.43, 0.0),
            ..d()
        },
    );
    assert!(
        blue[2] > blue[0] + 0.05 && blue[2] > blue[1] + 0.05,
        "{blue:?}"
    );
}

#[test]
fn hue_curves_touch_only_their_own_hue() {
    let (red, blue, gray) = ([0.7, 0.2, 0.2], [0.2, 0.2, 0.7], [0.5; 3]);
    // ค่าสูงเฉพาะรอบสีแดง (0 และ 1)
    let near_red = |x: f32| (1.0 - 6.0 * x.min(1.0 - x)).max(0.0);
    let toward_yellow = curve(4, |x| 0.5 + 0.5 * near_red(x));
    let gray_out = curve(5, |x| 0.5 - 0.5 * near_red(x));
    let darker = curve(6, |x| 0.5 - 0.5 * near_red(x));
    let turned = graded(red, toward_yellow.clone());
    assert!(
        turned[1] > turned[2] + 0.1,
        "red turns to yellow: {turned:?}"
    );
    let dull = graded(red, gray_out.clone());
    assert!((dull[0] - dull[1]).abs() < 0.03, "{dull:?}");
    let dark = graded(red, darker.clone());
    assert!(dark[0] < 0.3, "{dark:?}");
    for grade in [toward_yellow, gray_out, darker] {
        for other in [blue, gray] {
            let same = graded(other, grade.clone());
            for i in 0..3 {
                assert!((same[i] - other[i]).abs() < 0.015, "{other:?} {same:?}");
            }
        }
    }
}

/// เกณฑ์ของ M8: ซ้อนหลายเครื่องมือแล้วไล่เฉดยังละเอียดเท่าคิดครั้งเดียว
#[test]
fn stacked_tools_add_no_banding() {
    let picture = ramp();
    let exposure = |e: f32| {
        pass(
            Grade {
                exposure: e,
                ..Grade::default()
            },
            1.0,
        )
    };
    // สว่างขึ้นจนเกินขอบแล้วกลับ: ได้ภาพเดิมและครบทุกระดับ
    let back = compose(
        &picture,
        vec![exposure(1.5), exposure(-1.5), exposure(-1.0), exposure(1.0)],
        false,
    );
    let worst = back.iter().zip(&picture).map(|(a, b)| a.abs_diff(*b)).max();
    println!(
        "there and back: worst {worst:?}, levels {} of {}",
        levels(row(&back)),
        levels(row(&picture))
    );
    assert!(worst <= Some(1));
    assert!(levels(row(&back)) + 2 >= levels(row(&picture)));
    // แบ่งเป็นหลายขั้นเท่ากับทำขั้นเดียว
    let once = compose(&picture, vec![exposure(-0.8)], false);
    let many = compose(&picture, vec![exposure(-0.1); 8], false);
    let worst = many.iter().zip(&once).map(|(a, b)| a.abs_diff(*b)).max();
    let gap = |r: &[u8]| r.windows(2).map(|w| w[1].saturating_sub(w[0])).max();
    println!(
        "eight steps against one: worst {worst:?}, levels {} and {}, widest step {:?} and {:?}",
        levels(row(&many)),
        levels(row(&once)),
        gap(row(&many)),
        gap(row(&once))
    );
    assert!(worst <= Some(1));
    assert!(levels(row(&many)) + 1 >= levels(row(&once)));
    assert!(gap(row(&many)) <= gap(row(&once)), "no wider step");
}

/// ปรับโทนสุดทุกค่าแล้วส่วนที่สว่างกว่ายังไม่มืดกว่า จึงไม่เกิดขอบกลับด้านในไล่เฉด
#[test]
fn extreme_tone_settings_keep_the_order_of_brightness() {
    let picture = ramp();
    for bits in 0..16 {
        let v = |bit: i32| if bits >> bit & 1 == 1 { 1.0 } else { -1.0 };
        let grade = Grade {
            highlights: v(0),
            shadows: v(1),
            whites: v(2),
            blacks: v(3),
            ..Grade::default()
        };
        let out = compose(&picture, vec![pass(grade.clone(), 1.0)], false);
        assert!(row(&out).windows(2).all(|w| w[0] <= w[1]), "{grade:?}");
    }
}

/// ทุกเครื่องมือพร้อมกันกับภาพ 1080p ต้องเหลือเวลาให้ถอดรหัสและเข้ารหัส
#[test]
fn every_tool_at_once_is_fast_enough_for_playback() {
    let (w, h) = (1920, 1080);
    let yuv = vec![120; yuv420_len(w, h)];
    let mut grade = Grade {
        exposure: 0.2,
        contrast: 0.2,
        saturation: 0.2,
        temperature: 0.2,
        highlights: -0.3,
        shadows: 0.3,
        lift: wheel(0.1, 0.1, 0.0),
        gain: wheel(0.1, -0.1, 0.1),
        vignette: 0.4,
        vignette_size: 0.5,
        vignette_softness: 0.5,
        ..Grade::default()
    };
    grade.curves = std::array::from_fn(|i| {
        let bend = |x: usize| {
            if i < 4 {
                (x as f32 / 255.0).sqrt()
            } else {
                0.6
            }
        };
        Some((0..256).map(bend).collect())
    });
    let mut compositor = Compositor::new();
    let mut out = Vec::new();
    let mut times = Vec::new();
    for n in 0..60 {
        let layer = Layer {
            yuv: &yuv,
            alpha: None,
            width: w,
            height: h,
            placement: Placement::centered(w, h),
            opacity: 1.0,
            effects: vec![pass(grade.clone(), 1.0)],
            seed: 0,
        };
        out.clear();
        let start = std::time::Instant::now();
        compositor.compose(w, h, &[layer], &mut out).unwrap();
        // เฟรมแรก ๆ รวมเวลาเปิดการ์ดจอ
        if n >= 10 {
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }
    times.sort_by(f64::total_cmp);
    let median = times[times.len() / 2];
    println!(
        "all colour tools on 1080p: median {median:.1} ms, worst {:.1} ms",
        times[49]
    );
    // WARP บนเครื่องที่ไม่มีการ์ดจอช้ากว่านี้มาก จึงไม่บังคับ
    if ve_render::gpu_info().is_ok_and(|g| !g.software) {
        assert!(median < 20.0, "{median:.1} ms");
    }
}
