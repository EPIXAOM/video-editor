//! Transition ทุกแบบ: ปลายทั้งสองเท่ากับคลิปเดิม ตรงกลางเป็นของผสม และอีกฝั่งว่างได้
#![allow(clippy::unwrap_used)]

use ve_render::{Compositor, Layer, Mix, Placement, Transition, yuv420_len};

const W: u32 = 128;
const H: u32 = 72;

fn solid(y: u8) -> Vec<u8> {
    let mut yuv = vec![128; yuv420_len(W, H)];
    yuv[..(W * H) as usize].fill(y);
    yuv
}

fn layer(yuv: &[u8]) -> Layer<'_> {
    Layer {
        yuv,
        alpha: None,
        width: W,
        height: H,
        placement: Placement::centered(W, H),
        opacity: 1.0,
        effects: Vec::new(),
        seed: 0,
    }
}

/// พื้นหลัง 60, ภาพเดิม 100, ภาพใหม่ 200 คืนความสว่าง
fn render(mix: Mix, progress: f32, from: bool, to: bool) -> Vec<u8> {
    let (back, a, b) = (solid(60), solid(100), solid(200));
    let mut layers = vec![layer(&back)];
    let mut add = |yuv, on: bool| {
        on.then(|| {
            layers.push(layer(yuv));
            layers.len() - 1
        })
    };
    let (from, to) = (add(&a, from), add(&b, to));
    let t = Transition {
        from,
        to,
        mix,
        progress,
    };
    let mut out = Vec::new();
    Compositor::new()
        .compose_with(W, H, &layers, &[t], &mut out)
        .unwrap();
    out.truncate((W * H) as usize);
    out
}

fn px(luma: &[u8], x: u32, y: u32) -> i32 {
    i32::from(luma[(y * W + x) as usize])
}

const ALL: [Mix; 8] = [
    Mix::Dissolve,
    Mix::Dip { color: [0.0; 3] },
    Mix::Dip { color: [1.0; 3] },
    Mix::Wipe {
        direction: 0,
        softness: 0.1,
    },
    Mix::Slide { direction: 2 },
    Mix::Zoom { amount: 0.6 },
    Mix::Blur { radius: 20.0 },
    Mix::Wipe {
        direction: 3,
        softness: 0.0,
    },
];

#[test]
fn the_ends_are_the_two_pictures() {
    for mix in ALL {
        for (progress, want) in [(0.0, 100), (1.0, 200)] {
            let got = render(mix, progress, true, true);
            let worst = got.iter().map(|v| (i32::from(*v) - want).abs()).max();
            assert!(worst <= Some(1), "{mix:?} {progress}: {worst:?}");
        }
        // ฝั่งที่ว่างเห็นพื้นหลัง
        let got = render(mix, 0.0, false, true);
        assert!(got.iter().all(|v| v.abs_diff(60) <= 1), "{mix:?} fade in");
        let got = render(mix, 1.0, true, false);
        assert!(got.iter().all(|v| v.abs_diff(60) <= 1), "{mix:?} fade out");
    }
}

#[test]
fn the_middle_is_what_the_name_says() {
    let mid = |mix| render(mix, 0.5, true, true);
    let near = |got: i32, want: i32| assert!((got - want).abs() <= 2, "{got} != {want}");
    // ภาพทึบสองภาพรวมกันแล้วไม่เห็นพื้นหลัง
    near(px(&mid(Mix::Dissolve), 60, 30), 150);
    near(px(&render(Mix::Dissolve, 0.5, false, true), 60, 30), 130);
    near(px(&mid(Mix::Dip { color: [0.0; 3] }), 60, 30), 16);
    near(px(&mid(Mix::Dip { color: [1.0; 3] }), 60, 30), 235);
    let blur = mid(Mix::Blur { radius: 30.0 });
    // ขอบภาพไม่มืดลงจากการเบลอ
    near(px(&blur, 0, 0), 150);
    // ภาพใหม่อยู่ฝั่งต้นทางของทิศทาง
    let ends = |mix, a: (u32, u32), b: (u32, u32)| {
        let got = mid(mix);
        near(px(&got, a.0, a.1), 200);
        near(px(&got, b.0, b.1), 100);
    };
    let (left, right, top, bottom) = ((4, 36), (123, 36), (64, 4), (64, 67));
    let sides = [(left, right), (right, left), (top, bottom), (bottom, top)];
    for (direction, (new, old)) in (0..4).zip(sides) {
        ends(
            Mix::Wipe {
                direction,
                softness: 0.1,
            },
            new,
            old,
        );
        ends(Mix::Slide { direction }, new, old);
    }
}

/// Slide ย้ายเนื้อหา ส่วน Wipe เปิดเผยโดยเนื้อหาอยู่กับที่ และ Zoom ขยาย
#[test]
fn slide_and_zoom_move_the_picture() {
    let mut marked = solid(100);
    for y in 0..H as usize {
        marked[y * W as usize + 90] = 235;
        marked[y * W as usize + 91] = 235;
    }
    let b = solid(100);
    let at = |mix, progress| {
        let layers = [layer(&marked), layer(&b)];
        let t = Transition {
            from: Some(0),
            to: Some(1),
            mix,
            progress,
        };
        let mut out = Vec::new();
        Compositor::new()
            .compose_with(W, H, &layers, &[t], &mut out)
            .unwrap();
        (0..W).max_by_key(|x| px(&out, *x, 36)).unwrap()
    };
    assert_eq!(at(Mix::Slide { direction: 1 }, 0.25) / 2, 58 / 2);
    assert!((90..=91).contains(&at(
        Mix::Wipe {
            direction: 0,
            softness: 0.0
        },
        0.25
    )));
    // ห่างจากกลาง 27 ขยาย 1.25 เท่าเป็นราว 34
    let zoomed = at(Mix::Zoom { amount: 1.0 }, 0.25);
    assert!((96..=99).contains(&zoomed), "{zoomed}");
}
