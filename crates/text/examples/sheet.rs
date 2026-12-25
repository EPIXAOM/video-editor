//! วาดข้อความตัวอย่างเป็นไฟล์ PGM/PPM ไว้ดูด้วยตา: `cargo run -p ve-text --example sheet -- <โฟลเดอร์>`
#![allow(clippy::unwrap_used)]

use std::io::Write;
use ve_core::text::{Color, Text, title_presets};

fn save(folder: &str, name: &str, text: &Text) {
    let (w, h) = (1280usize, 720usize);
    let mut layer = Vec::new();
    let from = std::time::Instant::now();
    ve_text::draw(
        text,
        w as u32,
        h as u32,
        w as f64 / 1920.0,
        usize::MAX,
        &mut layer,
    )
    .unwrap();
    println!("{name}: {:?}", from.elapsed());
    let luma = w * h;
    let mut file = std::fs::File::create(format!("{folder}/{name}.ppm")).unwrap();
    writeln!(file, "P6 {w} {h} 255").unwrap();
    let mut rgb = Vec::with_capacity(luma * 3);
    for i in 0..luma {
        let c = (i / w / 2) * (w / 2) + (i % w) / 2;
        let y = (f64::from(layer[i]) - 16.0) / 219.0;
        let u = (f64::from(layer[luma + c]) - 128.0) / 224.0;
        let v = (f64::from(layer[luma * 5 / 4 + c]) - 128.0) / 224.0;
        let a = f64::from(layer[luma * 3 / 2 + i]) / 255.0;
        let paper = if (i / w / 40 + i % w / 40) % 2 == 0 {
            0.35
        } else {
            0.45
        };
        for value in [y + 1.5748 * v, y - 0.1873 * u - 0.4681 * v, y + 1.8556 * u] {
            rgb.push(((value * a + paper * (1.0 - a)) * 255.0).clamp(0.0, 255.0) as u8);
        }
    }
    file.write_all(&rgb).unwrap();
}

fn main() {
    let folder = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    for (i, preset) in title_presets().iter().enumerate() {
        save(&folder, &format!("title{i}"), &preset.text);
    }
    let words = "ที่ น้ำ ปั้น กู้ ผู้ เปี๊ยะ ซึ่ง ฟื้น ญี่ปุ่น ฐานะ ปฏิญาณ ฤๅษี";
    for (name, font, bold, italic) in [
        ("leelawadee", "Leelawadee UI", false, false),
        ("tahoma", "Tahoma", true, false),
        ("angsana", "Angsana New", false, true),
        ("arial", "Arial", true, true),
        ("missing", "ไม่มีฟอนต์นี้", false, false),
    ] {
        let text = Text {
            content: format!("{words}\n{font} Abc 123 😀🎬"),
            font: font.into(),
            size: 130.0,
            bold,
            italic,
            outline_width: if bold { 8.0 } else { 0.0 },
            outline_color: Color([200, 30, 60]),
            shadow_opacity: 80.0,
            ..Text::default()
        };
        save(&folder, name, &text);
    }
}
