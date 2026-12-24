//! เทียบภาพจากการ์ดจอกับการคัดลอกตรง และตรวจความโปร่งใส การหมุน และความเร็ว
#![allow(clippy::unwrap_used)]

use std::time::Instant;
use ve_render::{Compositor, Layer, Placement, gpu_info, yuv420_len};

/// ไล่สีทั้งแนวนอนและแนวตั้ง ไม่มีขอบคม และอยู่ในช่วงสีที่แสดงได้ เหมือนวิดีโอจริง
/// (ค่าที่อยู่นอกช่วงจะถูกตัดเมื่อแปลงเป็น RGB จึงกลับมาไม่ตรง)
fn gradient(width: u32, height: u32, seed: u32) -> Vec<u8> {
    let (w, h) = (width as usize, height as usize);
    let mut yuv = vec![0; yuv420_len(width, height)];
    for y in 0..h {
        for x in 0..w {
            yuv[y * w + x] = (60 + (x * 100 / w + y * 19 / h + seed as usize) % 120) as u8;
        }
    }
    let (cw, ch) = (w / 2, h / 2);
    for y in 0..ch {
        for x in 0..cw {
            yuv[w * h + y * cw + x] = (112 + (x * 30 / cw + seed as usize) % 32) as u8;
            yuv[w * h + cw * ch + y * cw + x] =
                (112 + (y * 30 / ch + seed as usize * 3) % 32) as u8;
        }
    }
    yuv
}

fn solid(width: u32, height: u32, y: u8) -> Vec<u8> {
    let luma = (width * height) as usize;
    let mut yuv = vec![128; yuv420_len(width, height)];
    yuv[..luma].fill(y);
    yuv
}

fn layer(yuv: &[u8], width: u32, height: u32, placement: Placement) -> Layer<'_> {
    Layer {
        yuv,
        alpha: None,
        width,
        height,
        placement,
        opacity: 1.0,
        effects: Vec::new(),
        seed: 0,
    }
}

fn at(center: (f32, f32)) -> Placement {
    Placement {
        center_x: center.0,
        center_y: center.1,
        ..Placement::centered(0, 0)
    }
}

#[test]
fn reports_the_graphics_adapter() {
    let info = gpu_info().unwrap();
    println!("{info:?}");
    assert!(!info.name.is_empty());
}

#[test]
fn opaque_layers_are_copied_exactly_and_the_gpu_agrees() {
    let (w, h) = (320, 180);
    let bottom = gradient(w, h, 0);
    // ภาพ 4:3 วางกลาง และภาพเล็กที่ล้นขอบขวาล่าง
    let middle = gradient(240, 180, 40);
    let corner = gradient(100, 60, 90);
    let layers = [
        layer(&bottom, w, h, Placement::centered(w, h)),
        layer(&middle, 240, 180, at((160.0, 90.0))),
        layer(&corner, 100, 60, at((300.0, 170.0))),
    ];
    let mut cpu = Vec::new();
    let mut plain = Compositor::new();
    plain.compose(w, h, &layers, &mut cpu).unwrap();
    assert!(!plain.used_gpu());
    // ตรวจการคัดลอกตรงด้วยค่าที่รู้
    assert_eq!(cpu[0], bottom[0]);
    assert_eq!(
        cpu[(h / 2 * w + w / 2) as usize],
        middle[(90 * 240 + 120) as usize]
    );
    assert_eq!(
        cpu[(179 * w + 319) as usize],
        corner[(39 * 100 + 69) as usize]
    );

    let mut gpu = Vec::new();
    let mut forced = Compositor::new().force_gpu();
    forced.compose(w, h, &layers, &mut gpu).unwrap();
    assert!(forced.used_gpu());
    let luma = (w * h) as usize;
    let worst =
        |range: std::ops::Range<usize>| range.map(|i| cpu[i].abs_diff(gpu[i])).max().unwrap();
    let (luma_worst, chroma_worst) = (worst(0..luma), worst(luma..cpu.len()));
    println!("largest difference: luma {luma_worst}, chroma {chroma_worst}");
    assert!(luma_worst <= 1, "luma {luma_worst}");
    // chroma ต่างที่ขอบชั้นเพราะการ์ดจอเฉลี่ยสี 2x2 ข้ามขอบ
    let close = (luma..cpu.len())
        .filter(|&i| cpu[i].abs_diff(gpu[i]) <= 2)
        .count();
    assert!(close * 100 >= (cpu.len() - luma) * 98, "{close}");
}

#[test]
fn half_transparent_white_over_black_is_mid_grey() {
    let (w, h) = (64, 64);
    let white = solid(w, h, 235);
    let mut out = Vec::new();
    let mut layer = layer(&white, w, h, Placement::centered(w, h));
    layer.opacity = 0.5;
    Compositor::new().compose(w, h, &[layer], &mut out).unwrap();
    // ผสมในค่าสี RGB เหมือนโปรแกรมตัดต่อทั่วไป: 16 + 219 × 0.5
    assert!(
        out[..(w * h) as usize]
            .iter()
            .all(|&y| (125..=126).contains(&y)),
        "{}",
        out[0]
    );
    assert!(
        out[(w * h) as usize..]
            .iter()
            .all(|&c| (127..=129).contains(&c))
    );
}

#[test]
fn rotation_turns_clockwise_and_scale_shrinks() {
    let (w, h) = (128, 128);
    // ครึ่งซ้ายขาว ครึ่งขวาดำ
    let mut half = solid(64, 32, 16);
    for row in 0..32 {
        half[row * 64..row * 64 + 32].fill(235);
    }
    let mut placement = Placement::centered(w, h);
    placement.rotation = 90.0;
    let mut out = Vec::new();
    Compositor::new()
        .compose(w, h, &[layer(&half, 64, 32, placement)], &mut out)
        .unwrap();
    let y = |x: u32, row: u32| out[(row * w + x) as usize];
    // หมุนตามเข็มนาฬิกา 90 องศา ด้านซ้ายขึ้นไปอยู่ด้านบน
    assert!(
        y(64, 40) > 220 && y(64, 88) < 30,
        "{} {}",
        y(64, 40),
        y(64, 88)
    );
    // นอกภาพยังดำ
    assert!(y(20, 64) < 20);

    placement.rotation = 0.0;
    placement.scale_x = 0.5;
    placement.scale_y = 0.5;
    let mut out = Vec::new();
    Compositor::new()
        .compose(w, h, &[layer(&half, 64, 32, placement)], &mut out)
        .unwrap();
    let y = |x: u32, row: u32| out[(row * w + x) as usize];
    // กว้างเหลือ 32 พิกเซล จาก x 48 ถึง 80
    assert!(
        y(50, 64) > 220 && y(78, 64) < 30 && y(44, 64) < 20,
        "{} {} {}",
        y(50, 64),
        y(78, 64),
        y(44, 64)
    );
}

#[test]
fn crop_removes_edges_without_moving_the_picture() {
    let (w, h) = (64, 64);
    let white = solid(w, h, 235);
    let mut placement = Placement::centered(w, h);
    placement.crop = [0.25, 0.0, 0.0, 0.5];
    let mut out = Vec::new();
    Compositor::new()
        .compose(w, h, &[layer(&white, w, h, placement)], &mut out)
        .unwrap();
    let y = |x: u32, row: u32| out[(row * w + x) as usize];
    assert!(y(8, 10) < 20, "left quarter cropped");
    assert!(y(40, 10) > 220);
    assert!(y(40, 50) < 20, "bottom half cropped");
}

#[test]
fn three_full_hd_layers_compose_fast_enough_for_playback() {
    let (w, h) = (1920, 1080);
    let layers_yuv: Vec<Vec<u8>> = (0..3).map(|i| gradient(w, h, i * 30)).collect();
    let mut compositor = Compositor::new();
    let mut out = Vec::new();
    let mut times = Vec::new();
    for frame in 0..40 {
        let layers: Vec<Layer<'_>> = layers_yuv
            .iter()
            .enumerate()
            .map(|(i, yuv)| {
                let mut placement = Placement::centered(w, h);
                placement.scale_x = 1.0 - i as f32 * 0.2;
                placement.scale_y = placement.scale_x;
                placement.rotation = frame as f32;
                Layer {
                    yuv,
                    alpha: None,
                    width: w,
                    height: h,
                    placement,
                    opacity: 0.8,
                    effects: Vec::new(),
                    seed: 0,
                }
            })
            .collect();
        out.clear();
        let started = Instant::now();
        compositor.compose(w, h, &layers, &mut out).unwrap();
        times.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    times.drain(..5);
    times.sort_by(f64::total_cmp);
    let median = times[times.len() / 2];
    println!(
        "{:?}: median {median:.1} ms, worst {:.1} ms per 1080p frame of 3 layers",
        gpu_info().unwrap().name,
        times.last().unwrap()
    );
    assert!(median < 33.0, "{median}");
}

#[test]
fn transparency_matches_between_cpu_and_gpu() {
    let (w, h) = (320, 180);
    let bottom = gradient(w, h, 0);
    let top = gradient(w, h, 70);
    // วงรีทึบตรงกลาง ขอบนุ่ม นอกวงโปร่งใส เหมือนโลโก้ PNG
    let alpha: Vec<u8> = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            let dx = (x as f32 - 160.0) / 100.0;
            let dy = (y as f32 - 90.0) / 60.0;
            ((1.2 - (dx * dx + dy * dy).sqrt()) * 5.0).clamp(0.0, 1.0) * 255.0
        })
        .map(|a| a.round() as u8)
        .collect();
    let layers = |opacity| {
        [
            layer(&bottom, w, h, Placement::centered(w, h)),
            Layer {
                yuv: &top,
                alpha: Some(&alpha),
                width: w,
                height: h,
                placement: Placement::centered(w, h),
                opacity,
                effects: Vec::new(),
                seed: 0,
            },
        ]
    };
    for opacity in [1.0, 0.6] {
        let (mut cpu, mut gpu) = (Vec::new(), Vec::new());
        let mut plain = Compositor::new();
        plain.compose(w, h, &layers(opacity), &mut cpu).unwrap();
        assert!(!plain.used_gpu());
        Compositor::new()
            .force_gpu()
            .compose(w, h, &layers(opacity), &mut gpu)
            .unwrap();
        let luma = (w * h) as usize;
        let worst = (0..luma).map(|i| cpu[i].abs_diff(gpu[i])).max().unwrap();
        let chroma = (luma..cpu.len())
            .map(|i| cpu[i].abs_diff(gpu[i]))
            .max()
            .unwrap();
        println!("opacity {opacity}: luma {worst}, chroma {chroma}");
        assert!(worst <= 2 && chroma <= 4, "{worst} {chroma}");
        // กลางวงเป็นชั้นบน มุมเป็นชั้นล่าง
        let centre = (90 * w + 160) as usize;
        if opacity == 1.0 {
            assert_eq!(cpu[centre], top[centre]);
        }
        assert_eq!(cpu[0], bottom[0]);
    }
}
