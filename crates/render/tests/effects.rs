//! Effect บนการ์ดจอ: ทุกตัวเปลี่ยนภาพจริง ความแรง 0 เท่ากับไม่มี ลำดับมีผล และได้ภาพเดิมทุกครั้ง
#![allow(clippy::unwrap_used)]

use std::time::Instant;
use ve_render::{Compositor, Effect, EffectPass, Layer, Placement, gpu_info, yuv420_len};

const W: u32 = 96;
const H: u32 = 64;

/// ลายตารางที่มีขอบคม ส่วนสว่างจัด และส่วนกลาง ไม่สมมาตรทั้งซ้ายขวาและบนล่าง
fn detailed(width: u32, height: u32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut yuv = vec![128; yuv420_len(width, height)];
    for y in 0..h {
        for x in 0..w {
            let check = (x / 4 + y / 4) % 2 == 0;
            let bright = x < w / 3 && y < h / 3;
            yuv[y * w + x] = if bright {
                235
            } else if check {
                60 + (x * 80 / w) as u8
            } else {
                150 + (y * 40 / h) as u8
            };
        }
    }
    let (cw, ch) = (w / 2, h / 2);
    for y in 0..ch {
        for x in 0..cw {
            yuv[w * h + y * cw + x] = 100 + (x * 50 / cw) as u8;
            yuv[w * h + cw * ch + y * cw + x] = 150 - (y * 40 / ch) as u8;
        }
    }
    yuv
}

fn solid(width: u32, height: u32, y: u8) -> Vec<u8> {
    let mut yuv = vec![128; yuv420_len(width, height)];
    yuv[..(width * height) as usize].fill(y);
    yuv
}

/// ชั้นขนาดครึ่งหนึ่งวางกลางภาพ ส่วนที่ล้นออก (เงา แสง) จึงเห็นได้
fn compose(yuv: &[u8], effects: Vec<EffectPass>, seed: u32) -> Vec<u8> {
    compose_with(Compositor::new(), yuv, effects, seed)
}

fn compose_with(
    mut compositor: Compositor,
    yuv: &[u8],
    effects: Vec<EffectPass>,
    seed: u32,
) -> Vec<u8> {
    let (lw, lh) = (W / 2, H / 2);
    let background = solid(W, H, 120);
    let layers = [
        Layer {
            yuv: &background,
            alpha: None,
            width: W,
            height: H,
            placement: Placement::centered(W, H),
            opacity: 1.0,
            effects: Vec::new(),
            seed: 0,
        },
        Layer {
            yuv,
            alpha: None,
            width: lw,
            height: lh,
            placement: Placement::centered(W, H),
            opacity: 1.0,
            effects,
            seed,
        },
    ];
    let mut out = Vec::new();
    compositor.compose(W, H, &layers, &mut out).unwrap();
    out
}

fn full(effect: Effect) -> Vec<EffectPass> {
    vec![EffectPass {
        effect,
        intensity: 1.0,
    }]
}

fn mean_difference(a: &[u8], b: &[u8]) -> f64 {
    let luma = (W * H) as usize;
    let total: u64 = a[..luma]
        .iter()
        .zip(&b[..luma])
        .map(|(x, y)| u64::from(x.abs_diff(*y)))
        .sum();
    total as f64 / luma as f64
}

fn luma_at(frame: &[u8], x: u32, y: u32) -> u8 {
    frame[(y * W + x) as usize]
}

fn samples() -> Vec<(&'static str, Effect)> {
    vec![
        (
            "blur",
            Effect::Blur {
                radius: 6.0,
                horizontal: true,
                vertical: true,
            },
        ),
        (
            "sharpen",
            Effect::Sharpen {
                amount: 2.0,
                radius: 2.0,
            },
        ),
        (
            "glow",
            Effect::Glow {
                strength: 1.5,
                threshold: 0.6,
                radius: 6.0,
            },
        ),
        (
            "shadow",
            Effect::Shadow {
                opacity: 0.9,
                dx: 5.0,
                dy: 5.0,
                softness: 3.0,
            },
        ),
        (
            "wave",
            Effect::Wave {
                amplitude: 4.0,
                wavelength: 20.0,
                phase: 0.5,
                vertical: false,
            },
        ),
        (
            "noise",
            Effect::Noise {
                amount: 0.5,
                color: true,
            },
        ),
        (
            "grain",
            Effect::Grain {
                amount: 0.9,
                size: 1.5,
            },
        ),
        (
            "vignette",
            Effect::Vignette {
                amount: 0.9,
                size: 0.2,
                softness: 0.5,
            },
        ),
        (
            "color",
            Effect::BasicColor {
                brightness: 0.3,
                contrast: 0.4,
                saturation: -0.8,
            },
        ),
        ("pixelate", Effect::Pixelate { size: 6.0 }),
        ("posterize", Effect::Posterize { levels: 3.0 }),
        (
            "flip",
            Effect::Flip {
                horizontal: true,
                vertical: false,
            },
        ),
        (
            "mirror",
            Effect::Mirror {
                position: 0.5,
                side: 0,
            },
        ),
    ]
}

#[test]
fn every_effect_changes_the_picture_and_zero_intensity_changes_nothing() {
    let picture = detailed(W / 2, H / 2);
    let plain = compose(&picture, Vec::new(), 0);
    for (name, effect) in samples() {
        let changed = compose(&picture, full(effect.clone()), 3);
        let difference = mean_difference(&plain, &changed);
        println!("{name}: mean difference {difference:.2}");
        assert!(difference > 0.5, "{name} did nothing ({difference})");
        let zero = vec![EffectPass {
            effect,
            intensity: 0.0,
        }];
        assert!(compose(&picture, zero, 3) == plain, "{name} at intensity 0");
    }
}

#[test]
fn half_intensity_is_halfway_between_off_and_full() {
    let picture = detailed(W / 2, H / 2);
    let effect = Effect::BasicColor {
        brightness: 0.4,
        contrast: 0.0,
        saturation: 0.0,
    };
    let off = compose(&picture, Vec::new(), 0);
    let on = compose(&picture, full(effect.clone()), 0);
    let half = compose(
        &picture,
        vec![EffectPass {
            effect,
            intensity: 0.5,
        }],
        0,
    );
    // จุดกลางชั้น ห่างจากขอบที่ผสมกับพื้น
    let (x, y) = (W / 2 + 3, H / 2 + 2);
    let expected = (f64::from(luma_at(&off, x, y)) + f64::from(luma_at(&on, x, y))) / 2.0;
    let got = f64::from(luma_at(&half, x, y));
    assert!((got - expected).abs() <= 1.5, "{got} vs {expected}");
}

#[test]
fn identity_values_keep_the_picture() {
    let picture = detailed(W / 2, H / 2);
    // เทียบกับการ์ดจอที่ไม่มี Effect เพราะลายทดสอบมีสีนอกช่วงที่แสดงได้ ซึ่งการ์ดจอตัดทิ้ง
    let plain = compose_with(Compositor::new().force_gpu(), &picture, Vec::new(), 0);
    for effect in [
        Effect::BasicColor {
            brightness: 0.0,
            contrast: 0.0,
            saturation: 0.0,
        },
        Effect::Blur {
            radius: 0.0,
            horizontal: true,
            vertical: true,
        },
        Effect::Sharpen {
            amount: 0.0,
            radius: 2.0,
        },
    ] {
        let same = compose(&picture, full(effect.clone()), 0);
        let worst = plain
            .iter()
            .zip(&same)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        // ผ่านการแปลงสีบนการ์ดจอ จึงต่างได้เล็กน้อยจากการปัดเศษ
        assert!(worst <= 3, "{effect:?} changed by {worst}");
    }
}

#[test]
fn the_order_of_blur_and_sharpen_matters() {
    let picture = detailed(W / 2, H / 2);
    let blur = EffectPass {
        effect: Effect::Blur {
            radius: 4.0,
            horizontal: true,
            vertical: true,
        },
        intensity: 1.0,
    };
    let sharpen = EffectPass {
        effect: Effect::Sharpen {
            amount: 3.0,
            radius: 1.5,
        },
        intensity: 1.0,
    };
    let blur_first = compose(&picture, vec![blur.clone(), sharpen.clone()], 0);
    let sharpen_first = compose(&picture, vec![sharpen, blur], 0);
    let difference = mean_difference(&blur_first, &sharpen_first);
    println!("blur then sharpen vs sharpen then blur: {difference:.2}");
    assert!(difference > 1.0);
}

#[test]
fn the_shadow_falls_below_and_right_outside_the_layer() {
    let white = solid(W / 2, H / 2, 235);
    let shadow = Effect::Shadow {
        opacity: 1.0,
        dx: 6.0,
        dy: 6.0,
        softness: 0.0,
    };
    let frame = compose(&white, full(shadow), 0);
    let (right, bottom) = (W / 2 + W / 4, H / 2 + H / 4);
    // ใต้มุมขวาล่างของชั้น มืดกว่าพื้น ส่วนมุมซ้ายบนไม่มีเงา
    assert!(luma_at(&frame, right + 3, bottom + 3) < 60);
    assert_eq!(luma_at(&frame, W / 4 - 3, H / 4 - 3), 120);
}

#[test]
fn random_effects_repeat_for_the_same_frame_and_change_between_frames() {
    let picture = detailed(W / 2, H / 2);
    let noise = full(Effect::Noise {
        amount: 0.6,
        color: false,
    });
    let a = compose(&picture, noise.clone(), 10);
    assert!(compose(&picture, noise.clone(), 10) == a);
    assert!(compose(&picture, noise, 11) != a);
}

#[test]
fn a_full_hd_chain_is_fast_enough_for_playback() {
    let info = gpu_info().unwrap();
    let (w, h) = (1920, 1080);
    let picture = solid(w, h, 140);
    let effects = vec![
        EffectPass {
            effect: Effect::Blur {
                radius: 20.0,
                horizontal: true,
                vertical: true,
            },
            intensity: 1.0,
        },
        EffectPass {
            effect: Effect::Glow {
                strength: 1.0,
                threshold: 0.7,
                radius: 30.0,
            },
            intensity: 1.0,
        },
        EffectPass {
            effect: Effect::Sharpen {
                amount: 1.0,
                radius: 2.0,
            },
            intensity: 1.0,
        },
        EffectPass {
            effect: Effect::Vignette {
                amount: 0.5,
                size: 0.6,
                softness: 0.5,
            },
            intensity: 1.0,
        },
    ];
    let mut compositor = Compositor::new();
    let mut out = Vec::new();
    let mut times = Vec::new();
    for _ in 0..6 {
        out.clear();
        let layer = Layer {
            yuv: &picture,
            alpha: None,
            width: w,
            height: h,
            placement: Placement {
                scale_x: 0.8,
                scale_y: 0.8,
                ..Placement::centered(w, h)
            },
            opacity: 1.0,
            effects: effects.clone(),
            seed: 0,
        };
        let started = Instant::now();
        compositor.compose(w, h, &[layer], &mut out).unwrap();
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let best = times[1..].iter().copied().fold(f64::MAX, f64::min);
    println!("{}: 4 effects at 1080p {best:.1} ms", info.name);
    if !info.software {
        assert!(best < 33.0, "{best} ms");
    }
}
