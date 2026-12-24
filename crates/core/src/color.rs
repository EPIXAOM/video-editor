//! Color Grading เป็น Effect ชนิดหนึ่ง ([`EffectKind::Grade`](crate::effect::EffectKind::Grade))
//! จึงย้ายลำดับใน Effect chain มี Keyframe เลิกทำ และเก็บเป็น Preset ได้เหมือน Effect อื่น
//!
//! ค่าตัวเลขอยู่ใน `Effect::params` ส่วนเส้นโค้งอยู่ใน `Effect::curves` และไม่มี Keyframe

use crate::effect::ParamSpec;

/// จุดบนเส้นโค้ง (x, y) ทั้งสองค่าอยู่ใน 0 ถึง 1
pub type CurvePoint = [f64; 2];

/// ลำดับตรงกับที่ส่งให้การ์ดจอ สามเส้นหลังเป็นเส้นตามสี (Hue) ซึ่งปลายสองข้างต่อกัน
pub const CURVES: [&str; 7] = [
    "master",
    "red",
    "green",
    "blue",
    "hueHue",
    "hueSaturation",
    "hueLuminance",
];
const FIRST_HUE_CURVE: usize = 4;
pub const MAX_POINTS: usize = 16;
pub const WHEELS: [&str; 4] = ["lift", "gamma", "gain", "offset"];
pub const RANGES: [&str; 3] = ["Shadows", "Midtones", "Highlights"];
pub const LUT_SIZE: usize = 256;

pub fn curve_index(name: &str) -> Option<usize> {
    CURVES.iter().position(|&c| c == name)
}

fn is_hue(index: usize) -> bool {
    index >= FIRST_HUE_CURVE
}

/// จุดเรียงจากซ้ายไปขวา ไม่ซ้อนกัน อยู่ในกรอบ เส้น RGB มีอย่างน้อยสองจุด
pub fn curve_ok(name: &str, points: &[CurvePoint]) -> bool {
    let Some(index) = curve_index(name) else {
        return false;
    };
    let least = if is_hue(index) { 1 } else { 2 };
    let inside = |v: f64| (0.0..=1.0).contains(&v);
    (least..=MAX_POINTS).contains(&points.len())
        && points.iter().all(|p| inside(p[0]) && inside(p[1]))
        && points.windows(2).all(|w| w[0][0] < w[1][0])
        // 0 กับ 1 คือสีเดียวกันบนเส้นที่ปลายต่อกัน
        && !(is_hue(index) && points.last().is_some_and(|p| p[0] >= 1.0))
}

/// เส้นนี้ไม่เปลี่ยนภาพ
fn is_flat(index: usize, points: &[CurvePoint]) -> bool {
    if is_hue(index) {
        points.iter().all(|p| p[1] == 0.5)
    } else {
        points.first().is_none_or(|p| p[0] == 0.0)
            && points.last().is_none_or(|p| p[0] == 1.0)
            && points.iter().all(|p| p[0] == p[1])
    }
}

/// ตารางของเส้นโค้ง None ถ้าเส้นไม่เปลี่ยนภาพ
/// เส้น RGB ช่อง `i` คือ x = i/255 ส่วนเส้นตามสีคือ x = i/256 เพราะปลายต่อกัน
pub fn curve_table(name: &str, points: &[CurvePoint]) -> Option<Vec<f32>> {
    let index = curve_index(name).filter(|_| curve_ok(name, points))?;
    if is_flat(index, points) {
        return None;
    }
    let steps = if is_hue(index) {
        LUT_SIZE
    } else {
        LUT_SIZE - 1
    };
    let curve = Curve::new(points, is_hue(index));
    let table = (0..LUT_SIZE).map(|i| curve.at(i as f64 / steps as f64) as f32);
    Some(table.collect())
}

/// เส้นผ่านทุกจุดแบบ monotone cubic (PCHIP) จึงไม่แกว่งเกินค่าของจุดข้างเคียง
/// `frontend/src/color/curve.ts` ใช้สูตรเดียวกันเพื่อวาดเส้น
pub struct Curve {
    points: Vec<CurvePoint>,
    slopes: Vec<f64>,
}

impl Curve {
    pub fn new(points: &[CurvePoint], periodic: bool) -> Self {
        let mut points = points.to_vec();
        if periodic && !points.is_empty() {
            let moved = |by: f64| points.iter().map(move |p| [p[0] + by, p[1]]);
            points = moved(-1.0)
                .chain(points.iter().copied())
                .chain(moved(1.0))
                .collect();
        }
        let secant = |i: usize| {
            let (a, b) = (points[i], points[i + 1]);
            (b[1] - a[1]) / (b[0] - a[0])
        };
        let last = points.len().saturating_sub(1);
        let slopes = (0..points.len())
            .map(|i| match i {
                _ if last == 0 => 0.0,
                0 => secant(0),
                i if i == last => secant(last - 1),
                i => {
                    let (before, after) = (secant(i - 1), secant(i));
                    if before * after <= 0.0 {
                        return 0.0;
                    }
                    let h0 = points[i][0] - points[i - 1][0];
                    let h1 = points[i + 1][0] - points[i][0];
                    let (w0, w1) = (2.0 * h1 + h0, h1 + 2.0 * h0);
                    (w0 + w1) / (w0 / before + w1 / after)
                }
            })
            .collect();
        Self { points, slopes }
    }

    pub fn at(&self, x: f64) -> f64 {
        let (Some(first), Some(last)) = (self.points.first(), self.points.last()) else {
            return x;
        };
        if x <= first[0] {
            return first[1];
        }
        if x >= last[0] {
            return last[1];
        }
        let i = self.points.partition_point(|p| p[0] <= x) - 1;
        let (a, b) = (self.points[i], self.points[i + 1]);
        let h = b[0] - a[0];
        let t = (x - a[0]) / h;
        let (t2, t3) = (t * t, t * t * t);
        let y = (2.0 * t3 - 3.0 * t2 + 1.0) * a[1]
            + (t3 - 2.0 * t2 + t) * h * self.slopes[i]
            + (3.0 * t2 - 2.0 * t3) * b[1]
            + (t3 - t2) * h * self.slopes[i + 1];
        y.clamp(0.0, 1.0)
    }
}

/// ค่าทุกตัวของ Color ค่าเริ่มต้นไม่เปลี่ยนภาพ
pub(crate) fn params() -> Vec<ParamSpec> {
    const EVEN: (f64, f64, f64) = (-100.0, 100.0, 0.0);
    let signed = |key, label| ParamSpec::number(key, label, "", EVEN, 1.0);
    let mut list = vec![ParamSpec::number(
        "exposure",
        "การรับแสง",
        "EV",
        (-5.0, 5.0, 0.0),
        0.01,
    )];
    list.extend(
        [
            ("brightness", "ความสว่าง"),
            ("contrast", "ความต่างสี"),
            ("saturation", "ความอิ่มสี"),
            ("temperature", "อุณหภูมิสี"),
            ("tint", "โทนเขียว–ม่วง"),
            ("highlights", "ส่วนสว่าง"),
            ("shadows", "ส่วนมืด"),
            ("whites", "จุดขาว"),
            ("blacks", "จุดดำ"),
            // x และ y คือตำแหน่งบนวงล้อสี จึงขยับแบบ Keyframe ได้โดยไม่ต้องหมุนมุม
            ("liftX", "Lift แนวนอน"),
            ("liftY", "Lift แนวตั้ง"),
            ("liftMaster", "Lift"),
            ("gammaX", "Gamma แนวนอน"),
            ("gammaY", "Gamma แนวตั้ง"),
            ("gammaMaster", "Gamma"),
            ("gainX", "Gain แนวนอน"),
            ("gainY", "Gain แนวตั้ง"),
            ("gainMaster", "Gain"),
            ("offsetX", "Offset แนวนอน"),
            ("offsetY", "Offset แนวตั้ง"),
            ("offsetMaster", "Offset"),
            ("balanceShadowsRed", "ฟ้า–แดง"),
            ("balanceShadowsGreen", "ม่วง–เขียว"),
            ("balanceShadowsBlue", "เหลือง–น้ำเงิน"),
            ("balanceMidtonesRed", "ฟ้า–แดง"),
            ("balanceMidtonesGreen", "ม่วง–เขียว"),
            ("balanceMidtonesBlue", "เหลือง–น้ำเงิน"),
            ("balanceHighlightsRed", "ฟ้า–แดง"),
            ("balanceHighlightsGreen", "ม่วง–เขียว"),
            ("balanceHighlightsBlue", "เหลือง–น้ำเงิน"),
            ("vignetteAmount", "ความมืดของขอบ"),
        ]
        .map(|(key, label)| signed(key, label)),
    );
    list.push(ParamSpec::number(
        "vignetteSize",
        "ขนาดส่วนตรงกลาง",
        "%",
        (0.0, 100.0, 60.0),
        1.0,
    ));
    list.push(ParamSpec::number(
        "vignetteSoftness",
        "ความนุ่มของขอบ",
        "%",
        (1.0, 100.0, 50.0),
        1.0,
    ));
    list
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn curves_pass_through_their_points_and_never_overshoot() {
        let points = [[0.0, 0.1], [0.3, 0.2], [0.5, 0.8], [0.8, 0.8], [1.0, 1.0]];
        let curve = Curve::new(&points, false);
        for p in points {
            assert!((curve.at(p[0]) - p[1]).abs() < 1e-12);
        }
        let values: Vec<f64> = (0..=1000)
            .map(|i| curve.at(f64::from(i) / 1000.0))
            .collect();
        assert!(values.windows(2).all(|w| w[1] >= w[0] - 1e-12), "rising");
        assert!((curve.at(0.65) - 0.8).abs() < 1e-12, "flat between equals");
    }

    /// ค่าอ้างอิงเดียวกับ `frontend/src/color/curve.test.ts`
    #[test]
    fn reference_values_shared_with_the_drawing() {
        let curve = Curve::new(&[[0.0, 0.0], [0.25, 0.4], [1.0, 1.0]], false);
        let got = [0.1, 0.25, 0.6, 0.9].map(|x| (curve.at(x) * 1e4).round() / 1e4);
        assert_eq!(got, [0.1713, 0.4, 0.7128, 0.9238]);
        let hue = Curve::new(&[[0.1, 0.9], [0.6, 0.3]], true);
        let got = [0.0, 0.35, 0.85, 0.99].map(|x| (hue.at(x) * 1e4).round() / 1e4);
        assert_eq!(got, [0.8376, 0.6, 0.6, 0.8257]);
    }

    #[test]
    fn hue_curves_join_at_both_ends_and_flat_curves_do_nothing() {
        let hue = Curve::new(&[[0.05, 0.9], [0.5, 0.2], [0.95, 0.7]], true);
        assert!((hue.at(0.0) - hue.at(1.0)).abs() < 1e-12);
        assert!(curve_table("hueHue", &[[0.2, 0.5], [0.7, 0.5]]).is_none());
        assert!(curve_table("master", &[[0.0, 0.0], [0.4, 0.4], [1.0, 1.0]]).is_none());
        assert_eq!(
            curve_table("red", &[[0.0, 1.0], [1.0, 0.0]]).unwrap()[255],
            0.0
        );
        let one = curve_table("hueSaturation", &[[0.3, 0.8]]).unwrap();
        assert!(one.iter().all(|v| (v - 0.8).abs() < 1e-6));
    }

    #[test]
    fn bad_curves_are_refused() {
        for (name, points) in [
            ("nope", vec![[0.0, 0.0], [1.0, 1.0]]),
            ("red", vec![[0.0, 0.0]]),
            ("red", vec![[0.5, 0.0], [0.5, 1.0]]),
            ("red", vec![[0.0, 0.0], [1.0, 1.2]]),
            ("red", vec![[0.0, f64::NAN], [1.0, 1.0]]),
            ("hueHue", vec![]),
            ("hueHue", vec![[1.0, 0.5]]),
            ("red", (0..17).map(|i| [f64::from(i) / 16.0; 2]).collect()),
        ] {
            assert!(!curve_ok(name, &points), "{name} {points:?}");
        }
    }
}
