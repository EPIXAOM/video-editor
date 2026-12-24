//! เครื่องที่ไม่มีการ์ดจอใช้ WARP ของ Windows ได้ แยกไฟล์เพราะเลือกการ์ดจอได้ครั้งเดียวต่อ process
#![allow(clippy::unwrap_used)]

use std::time::Instant;
use ve_render::{Compositor, Layer, Placement, gpu_info, yuv420_len};

#[test]
fn software_rendering_gives_the_same_picture() {
    // SAFETY: test เดียวในไฟล์นี้ ไม่มี thread อื่นอ่านตัวแปรสภาพแวดล้อมพร้อมกัน
    unsafe { std::env::set_var("VE_GPU", "warp") };
    let info = gpu_info().unwrap();
    println!("{info:?}");
    assert!(info.software, "{info:?}");
    let (w, h) = (1920, 1080);
    let mut white = vec![128; yuv420_len(w, h)];
    white[..(w * h) as usize].fill(235);
    let mut out = Vec::new();
    let mut compositor = Compositor::new();
    let started = Instant::now();
    for _ in 0..10 {
        out.clear();
        let mut placement = Placement::centered(w, h);
        placement.scale_x = 0.5;
        placement.scale_y = 0.5;
        let layer = Layer {
            yuv: &white,
            alpha: None,
            width: w,
            height: h,
            placement,
            opacity: 0.5,
            effects: Vec::new(),
            seed: 0,
        };
        compositor.compose(w, h, &[layer], &mut out).unwrap();
    }
    println!(
        "WARP: {:.1} ms per 1080p frame",
        started.elapsed().as_secs_f64() * 100.0
    );
    let y = |x: u32, row: u32| out[(row * w + x) as usize];
    assert!((125..=126).contains(&y(960, 540)), "{}", y(960, 540));
    assert_eq!(y(100, 100), 16);
}
