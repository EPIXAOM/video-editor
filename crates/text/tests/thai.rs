//! ข้อความไทยที่มีสระและวรรณยุกต์ซ้อนต้องวาดถูก ตามเกณฑ์ของ M10
#![allow(clippy::unwrap_used)]

use ve_core::text::{Align, Color, FALLBACK_FONT, Text, title_presets};
use ve_text::{draw, font_families, inspect, measure, missing_fonts, typed};

const WORDS: [&str; 10] = ["ที่", "น้ำ", "ปั้น", "กู้", "ผู้", "เปี๊ยะ", "ซึ่ง", "ฟื้น", "ญู่ปุ่น", "ฐานะ"];
const W: u32 = 640;
const H: u32 = 360;

fn text(content: &str) -> Text {
    Text {
        content: content.into(),
        size: 160.0,
        ..Text::default()
    }
}

/// Alpha ของข้อความ
fn ink(t: &Text) -> Vec<u8> {
    ink_typed(t, usize::MAX)
}

fn ink_typed(t: &Text, typed: usize) -> Vec<u8> {
    let mut out = Vec::new();
    draw(t, W, H, 1.0, typed, &mut out).unwrap();
    assert_eq!(out.len(), (W * H * 5 / 2) as usize);
    out.split_off((W * H * 3 / 2) as usize)
}

/// จำนวนกลุ่มหมึกที่แยกกัน เช่น "กู้" มีสามกลุ่ม: ก, อู, ไม้โท
fn islands(ink: &[u8]) -> Vec<(usize, usize, usize)> {
    let (w, h) = (W as usize, H as usize);
    let mut seen = vec![false; ink.len()];
    let mut found = Vec::new();
    for start in 0..ink.len() {
        if seen[start] || ink[start] < 100 {
            continue;
        }
        let (mut size, mut top, mut bottom) = (0, h, 0);
        let mut queue = vec![start];
        seen[start] = true;
        while let Some(at) = queue.pop() {
            let (x, y) = (at % w, at / w);
            (size, top, bottom) = (size + 1, top.min(y), bottom.max(y));
            for (nx, ny) in [
                (x + 1, y),
                (x.wrapping_sub(1), y),
                (x, y + 1),
                (x, y.wrapping_sub(1)),
            ] {
                let next = ny.wrapping_mul(w).wrapping_add(nx);
                if nx < w && ny < h && !seen[next] && ink[next] >= 100 {
                    seen[next] = true;
                    queue.push(next);
                }
            }
        }
        if size > 20 {
            found.push((size, top, bottom));
        }
    }
    found.sort_by_key(|f| f.1);
    found
}

#[test]
fn every_mark_has_a_shape() {
    let mut fonts = vec![FALLBACK_FONT.to_owned()];
    // ฟอนต์ที่ไม่มีอักษรไทยต้องยืมจากฟอนต์อื่น ไม่ใช่กล่องว่าง
    fonts.extend(["Tahoma", "Arial", "Consolas"].map(str::to_owned));
    for font in fonts {
        for word in WORDS {
            let t = Text {
                font: font.clone(),
                ..text(word)
            };
            assert_eq!(inspect(&t, W, H).unwrap().0, 0, "{word} in {font}");
        }
    }
}

/// สระและวรรณยุกต์ที่ซ้อนกันต้องไม่ทับกัน ไม่ทับพยัญชนะ และอยู่บนหรือล่างถูกด้าน
#[test]
fn stacked_marks_do_not_touch() {
    for (word, parts) in [("ที่", 3), ("ปั้น", 4), ("กู้", 3), ("ซึ่ง", 4), ("น้ำ", 4)]
    {
        let found = islands(&ink(&text(word)));
        assert_eq!(found.len(), parts, "{word}: {found:?}");
    }
    // ไม้โทอยู่เหนือ ก และสระอูอยู่ใต้ ก
    let [tone, base, vowel] = islands(&ink(&text("กู้")))[..] else {
        panic!("three parts");
    };
    assert!(tone.2 < base.1 + 4, "{tone:?} above {base:?}");
    assert!(vowel.1 > base.2 - 4, "{vowel:?} below {base:?}");
    // ไม้เอกของ "ที่" อยู่เหนือสระอี ซึ่งอยู่เหนือ ท
    let marks = islands(&ink(&text("ที่")));
    assert!(
        marks[0].2 <= marks[1].2 && marks[1].2 <= marks[2].1 + 4,
        "{marks:?}"
    );
}

#[test]
fn marks_add_no_width() {
    let width = |s: &str| {
        let b = measure(&text(s), 4000, H).unwrap();
        b.right - b.left
    };
    for (plain, marked) in [("ทกทก", "ที่กทก"), ("ปนปน", "ปนปั้น"), ("กผกผ", "กผกู้ผ")]
    {
        let (a, b) = (width(plain), width(marked));
        assert!((a - b).abs() < 12.0, "{plain} {a} / {marked} {b}");
    }
}

#[test]
fn lines_break_between_thai_words() {
    let t = Text {
        size: 60.0,
        ..text("ภาษาไทยไม่มีช่องว่างระหว่างคำจึงต้องตัดบรรทัดที่ขอบคำ")
    };
    let (_, lines) = inspect(&t, W, H).unwrap();
    assert!(lines.len() > 1, "{lines:?}");
    let words = [
        "ภาษา",
        "ไทย",
        "ไม่",
        "มี",
        "ช่อง",
        "ว่าง",
        "ระหว่าง",
        "คำ",
        "จึง",
        "ต้อง",
        "ตัด",
        "บรรทัด",
        "ที่",
        "ขอบ",
        "คำ",
    ];
    let mut ends = vec![0];
    for word in words {
        ends.push(ends[ends.len() - 1] + word.chars().count());
    }
    let mut at = 0;
    for line in &lines {
        at += line.chars().count();
        assert!(ends.contains(&at), "broke inside a word: {lines:?}");
    }
}

#[test]
fn a_missing_font_is_reported_and_replaced() {
    let gone = "Font That Does Not Exist";
    let names = [gone, FALLBACK_FONT, gone, "tahoma"];
    assert_eq!(missing_fonts(names).unwrap(), [gone]);
    let other = Text {
        font: gone.into(),
        ..text("กู้")
    };
    assert_eq!(ink(&other), ink(&text("กู้")), "drawn with the fallback");
    let all = font_families().unwrap();
    let fallback = all.iter().find(|f| f.name == FALLBACK_FONT).unwrap();
    assert!(fallback.thai);
    let arial = all.iter().find(|f| f.name == "Arial").unwrap();
    assert!(!arial.thai);
}

#[test]
fn styles_change_the_picture() {
    let count = |t: &Text| ink(t).iter().map(|v| u64::from(*v)).sum::<u64>();
    let plain = text("กข");
    let base = count(&plain);
    let bold = Text {
        bold: true,
        ..plain.clone()
    };
    let italic = Text {
        italic: true,
        ..plain.clone()
    };
    let outline = Text {
        outline_width: 6.0,
        ..plain.clone()
    };
    let shadow = Text {
        shadow_opacity: 100.0,
        shadow_distance: 20.0,
        ..plain.clone()
    };
    let paper = Text {
        background_opacity: 100.0,
        ..plain.clone()
    };
    assert!(count(&bold) > base * 11 / 10);
    assert_ne!(ink(&italic), ink(&plain));
    for (name, t) in [
        ("outline", &outline),
        ("shadow", &shadow),
        ("background", &paper),
    ] {
        assert!(count(t) > base * 5 / 4, "{name}");
        // ของที่เพิ่มอยู่ใต้ตัวอักษร ไม่ลบส่วนใดออก
        assert!(
            ink(&plain)
                .iter()
                .zip(ink(t))
                .all(|(a, b)| b >= a.saturating_sub(2)),
            "{name}"
        );
    }
    let left = |align| {
        let t = Text {
            align,
            size: 60.0,
            ..plain.clone()
        };
        measure(&t, W, H).unwrap()
    };
    let (l, c, r) = (left(Align::Left), left(Align::Center), left(Align::Right));
    assert!(l.left < c.left && c.left < r.left);
    assert!((c.left + c.right).abs() < 4.0, "{c:?}");
    assert!(l.left >= -0.45 * f64::from(W) - 4.0);
}

#[test]
fn the_background_covers_every_letter() {
    let plain = Text {
        italic: true,
        bold: true,
        outline_width: 8.0,
        ..text("ที่กู้")
    };
    let paper = Text {
        background_opacity: 100.0,
        background_padding: 0.0,
        ..plain.clone()
    };
    let b = measure(&paper, W, H).unwrap();
    for (i, a) in ink(&plain).iter().enumerate() {
        let x = (i % W as usize) as f64 - f64::from(W) / 2.0;
        assert!(
            *a < 30 || (x > b.left - 2.0 && x < b.right + 1.0),
            "{x} {b:?}"
        );
    }
}

#[test]
fn the_box_matches_the_ink_and_reports_overflow() {
    for t in [
        text("ที่กู้"),
        Text {
            background_opacity: 100.0,
            size: 80.0,
            color: Color([1, 2, 3]),
            ..text("ปั้น")
        },
        Text {
            outline_width: 8.0,
            line_spacing: 180.0,
            size: 60.0,
            ..text("น้ำ\nกู้")
        },
    ] {
        let b = measure(&t, W, H).unwrap();
        assert!(!b.clipped, "{b:?}");
        let ink = ink(&t);
        for (i, a) in ink.iter().enumerate() {
            let x = (i % W as usize) as f64 - f64::from(W) / 2.0;
            let y = (i / W as usize) as f64 - f64::from(H) / 2.0;
            let inside =
                x > b.left - 2.0 && x < b.right + 1.0 && y > b.top - 2.0 && y < b.bottom + 1.0;
            assert!(*a == 0 || inside, "ink at {x},{y} outside {b:?}");
        }
    }
    let long = Text {
        size: 100.0,
        ..text("หนึ่ง\nสอง\nสาม\nสี่\nห้า")
    };
    assert!(measure(&long, W, H).unwrap().clipped);
}

#[test]
fn typing_shows_whole_letters_in_order() {
    // "กู้ที่" คือสองกลุ่ม สระและวรรณยุกต์มาพร้อมพยัญชนะ
    let t = text("กู้ที่");
    assert_eq!(typed(&t, 0.5).unwrap(), 1);
    let (none, one, two) = (ink_typed(&t, 0), ink_typed(&t, 1), ink_typed(&t, 2));
    assert!(none.iter().all(|v| *v == 0));
    assert_eq!(
        islands(&one).len(),
        3,
        "the consonant comes with both marks"
    );
    assert_eq!(two, ink(&t));
    // ตัวที่พิมพ์แล้วไม่ขยับเมื่อตัวต่อไปมา
    assert!(one.iter().zip(&two).all(|(a, b)| b >= a));
}

#[test]
fn odd_content_does_not_fail() {
    for content in [
        "",
        " ",
        "\n\n",
        "\r\n",
        "้้้้",
        "\u{200b}",
        "👨‍👩‍👧‍👦",
        "שלום",
        "a\u{0}b",
    ] {
        let t = text(content);
        ink(&t);
        measure(&t, W, H).unwrap();
        typed(&t, 0.3).unwrap();
        ink_typed(&t, 1);
    }
    for preset in title_presets() {
        let (t, ..) = preset.fitted(W, H);
        assert!(!measure(&t, W, H).unwrap().clipped, "{}", preset.name);
    }
}

#[test]
fn several_threads_can_draw() {
    let expected = ink(&text("ปั้น"));
    let threads: Vec<_> = (0..4)
        .map(|_| std::thread::spawn(|| ink(&text("ปั้น"))))
        .collect();
    for thread in threads {
        assert_eq!(thread.join().unwrap(), expected);
    }
}
