//! ตำแหน่ง ขนาด การหมุน การตัดขอบ และความทึบของคลิปภาพ ค่าแต่ละตัวมี Keyframe ได้

use crate::timeline::Frame;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Interpolation {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    /// เส้นโค้งแบบเดียวกับ CSS cubic-bezier จุดควบคุม x อยู่ในช่วง 0 ถึง 1
    Bezier {
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
    },
    /// ค่าคงเดิมจนถึง Keyframe ถัดไป
    Hold,
}

impl Interpolation {
    /// สัดส่วนของการเปลี่ยนค่า ณ สัดส่วนเวลา `t` ระหว่างสอง Keyframe
    pub fn progress(self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::EaseIn => cubic_bezier(0.42, 0.0, 1.0, 1.0, t),
            Self::EaseOut => cubic_bezier(0.0, 0.0, 0.58, 1.0, t),
            Self::EaseInOut => cubic_bezier(0.42, 0.0, 0.58, 1.0, t),
            Self::Bezier { x1, y1, x2, y2 } => cubic_bezier(x1, y1, x2, y2, t),
            Self::Hold => {
                if t >= 1.0 {
                    1.0
                } else {
                    0.0
                }
            }
        }
    }
}

/// หาค่า y ของเส้นโค้งที่ x = `t` จุดปลายคือ (0,0) และ (1,1)
fn cubic_bezier(x1: f64, y1: f64, x2: f64, y2: f64, t: f64) -> f64 {
    let (x1, x2) = (x1.clamp(0.0, 1.0), x2.clamp(0.0, 1.0));
    let curve = |a: f64, b: f64, s: f64| {
        3.0 * a * s * (1.0 - s).powi(2) + 3.0 * b * s * s * (1.0 - s) + s.powi(3)
    };
    // x เพิ่มขึ้นเสมอเมื่อ x1 และ x2 อยู่ใน 0..1 จึงแบ่งครึ่งหาได้แน่นอน
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..60 {
        let mid = (low + high) / 2.0;
        if curve(x1, x2, mid) < t {
            low = mid;
        } else {
            high = mid;
        }
    }
    curve(y1, y2, (low + high) / 2.0)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Keyframe {
    /// นับจากต้นคลิป
    #[ts(type = "number")]
    pub frame: Frame,
    pub value: f64,
    /// วิธีเปลี่ยนไปยัง Keyframe ถัดไป
    pub interpolation: Interpolation,
}

/// ถ้าไม่มี Keyframe ใช้ `value` ตลอดคลิป
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Param {
    pub value: f64,
    /// เรียงตาม frame ไม่ซ้ำกัน
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<Keyframe>>", optional)]
    pub keyframes: Vec<Keyframe>,
}

impl Param {
    pub const fn new(value: f64) -> Self {
        Self {
            value,
            keyframes: Vec::new(),
        }
    }

    /// ค่า ณ เฟรมที่ `frame` นับจากต้นคลิป ก่อน Keyframe แรกและหลัง Keyframe สุดท้ายค่าคงที่
    pub fn at(&self, frame: Frame) -> f64 {
        let keys = &self.keyframes;
        let Some(first) = keys.first() else {
            return self.value;
        };
        let after = keys.partition_point(|k| k.frame <= frame);
        if after == 0 {
            return first.value;
        }
        let from = keys[after - 1];
        let Some(to) = keys.get(after) else {
            return from.value;
        };
        let t = (frame - from.frame) as f64 / (to.frame - from.frame) as f64;
        from.value + (to.value - from.value) * from.interpolation.progress(t)
    }

    pub(crate) fn is(&self, value: f64) -> bool {
        self.keyframes.is_empty() && self.value == value
    }

    /// ตั้งค่า ถ้ามี Keyframe จะแก้ตัวที่ `at` หรือเพิ่มใหม่โดยใช้วิธีเปลี่ยนค่าเดียวกับตัวก่อนหน้า
    pub fn set_at(&mut self, at: Frame, value: f64) {
        if self.keyframes.is_empty() {
            self.value = value;
            return;
        }
        match self.keyframes.binary_search_by_key(&at, |k| k.frame) {
            Ok(i) => self.keyframes[i].value = value,
            Err(i) => {
                let interpolation = self.interpolation_before(i);
                self.keyframes.insert(
                    i,
                    Keyframe {
                        frame: at,
                        value,
                        interpolation,
                    },
                );
            }
        }
    }

    /// เพิ่ม Keyframe ที่ `at` ด้วยค่าปัจจุบัน หรือลบถ้ามีอยู่แล้ว
    /// ลบตัวสุดท้ายแล้วค่าคงที่ตลอดคลิปเท่ากับค่า ณ เฟรมนั้น
    pub fn toggle_at(&mut self, at: Frame) {
        let now = self.at(at);
        match self.keyframes.binary_search_by_key(&at, |k| k.frame) {
            Ok(i) => {
                self.keyframes.remove(i);
                if self.keyframes.is_empty() {
                    self.value = now;
                }
            }
            Err(i) => {
                let interpolation = self.interpolation_before(i);
                self.keyframes.insert(
                    i,
                    Keyframe {
                        frame: at,
                        value: now,
                        interpolation,
                    },
                );
            }
        }
    }

    /// วิธีเปลี่ยนค่าจาก Keyframe ที่ `at` ไปยังตัวถัดไป ถ้าไม่มี Keyframe ที่ `at` ไม่เปลี่ยนอะไร
    pub fn set_interpolation_at(&mut self, at: Frame, interpolation: Interpolation) {
        if let Ok(i) = self.keyframes.binary_search_by_key(&at, |k| k.frame) {
            self.keyframes[i].interpolation = interpolation;
        }
    }

    fn interpolation_before(&self, index: usize) -> Interpolation {
        index
            .checked_sub(1)
            .map_or(Interpolation::Linear, |p| self.keyframes[p].interpolation)
    }

    /// คูณค่าทุกค่าแล้วจำกัดให้อยู่ใน `range`
    pub(crate) fn scale(&mut self, by: f64, range: &std::ops::RangeInclusive<f64>) {
        self.map(range, |v| v * by);
    }

    /// บวกค่าทุกค่าแล้วจำกัดให้อยู่ใน `range`
    pub(crate) fn offset(&mut self, by: f64, range: &std::ops::RangeInclusive<f64>) {
        self.map(range, |v| v + by);
    }

    fn map(&mut self, range: &std::ops::RangeInclusive<f64>, change: impl Fn(f64) -> f64) {
        let changed = |v: f64| change(v).clamp(*range.start(), *range.end());
        self.value = changed(self.value);
        for key in &mut self.keyframes {
            key.value = changed(key.value);
        }
    }

    /// เลื่อน Keyframe ที่อยู่ใน `frames` ตัวอื่นที่อยู่ตรงปลายทางถูกแทน
    pub(crate) fn move_keys(&mut self, frames: &BTreeSet<Frame>, by: Frame) {
        let keys = std::mem::take(&mut self.keyframes);
        let (mut moved, mut kept): (Vec<_>, Vec<_>) =
            keys.into_iter().partition(|k| frames.contains(&k.frame));
        moved.iter_mut().for_each(|k| k.frame += by);
        kept.retain(|k| !moved.iter().any(|m| m.frame == k.frame));
        kept.append(&mut moved);
        kept.sort_by_key(|k| k.frame);
        self.keyframes = kept;
    }

    /// ลบ Keyframe ที่อยู่ใน `frames` ถ้าไม่เหลือเลยค่าคงที่เท่ากับตัวแรกที่ลบ
    pub(crate) fn remove_keys(&mut self, frames: &BTreeSet<Frame>) {
        let first = self.keyframes.iter().find(|k| frames.contains(&k.frame));
        let Some(value) = first.map(|k| k.value) else {
            return;
        };
        self.keyframes.retain(|k| !frames.contains(&k.frame));
        if self.keyframes.is_empty() {
            self.value = value;
        }
    }

    /// เลื่อน Keyframe ทุกตัวไปก่อน `by` เฟรม
    pub fn shift(&mut self, by: Frame) {
        for key in &mut self.keyframes {
            key.frame -= by;
        }
    }

    /// แปลงตำแหน่ง Keyframe เมื่ออัตราเฟรมเปลี่ยน สองตัวที่ตกเฟรมเดียวกันเก็บตัวหลัง
    pub fn retime(&mut self, convert: &impl Fn(Frame) -> Frame) {
        let keys = &mut self.keyframes;
        for key in keys.iter_mut() {
            key.frame = convert(key.frame);
        }
        keys.reverse();
        keys.dedup_by_key(|k| k.frame);
        keys.reverse();
    }

    pub(crate) fn check(&self, range: &std::ops::RangeInclusive<f64>) -> bool {
        let sorted = self.keyframes.windows(2).all(|w| w[0].frame < w[1].frame);
        let values = std::iter::once(self.value).chain(self.keyframes.iter().map(|k| k.value));
        sorted && values.into_iter().all(|v| range.contains(&v))
    }
}

/// ค่าที่ปรับได้ ชื่อเดียวกับฟิลด์ใน [`Transform`]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum ParamKind {
    X,
    Y,
    Scale,
    Rotation,
    Opacity,
    CropLeft,
    CropTop,
    CropRight,
    CropBottom,
}

impl ParamKind {
    pub const ALL: [Self; 9] = [
        Self::X,
        Self::Y,
        Self::Scale,
        Self::Rotation,
        Self::Opacity,
        Self::CropLeft,
        Self::CropTop,
        Self::CropRight,
        Self::CropBottom,
    ];

    pub fn default_value(self) -> f64 {
        match self {
            Self::Scale | Self::Opacity => 100.0,
            _ => 0.0,
        }
    }

    pub fn range(self) -> std::ops::RangeInclusive<f64> {
        match self {
            // ไกลจากภาพพอให้เลื่อนออกนอกจอได้ทุกขนาดโปรเจกต์
            Self::X | Self::Y => -100_000.0..=100_000.0,
            Self::Scale => 0.0..=1000.0,
            Self::Rotation => -36_000.0..=36_000.0,
            Self::Opacity => 0.0..=100.0,
            // ตัดทั้งสองด้านรวมกันได้ไม่ถึงทั้งภาพ ตรวจใน `Transform::check`
            Self::CropLeft | Self::CropTop | Self::CropRight | Self::CropBottom => 0.0..=99.0,
        }
    }
}

/// ตำแหน่งเป็นพิกเซลของโปรเจกต์ห่างจากกึ่งกลางภาพ แกน y ชี้ลง
/// ขนาด ความทึบ และการตัดขอบเป็นร้อยละ การตัดขอบคิดจากขนาดภาพของคลิป
/// การหมุนเป็นองศาตามเข็มนาฬิกา
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default, rename_all = "camelCase")]
pub struct Transform {
    pub x: Param,
    pub y: Param,
    pub scale: Param,
    pub rotation: Param,
    pub opacity: Param,
    pub crop_left: Param,
    pub crop_top: Param,
    pub crop_right: Param,
    pub crop_bottom: Param,
}

impl Default for Transform {
    fn default() -> Self {
        let p = |kind: ParamKind| Param::new(kind.default_value());
        Self {
            x: p(ParamKind::X),
            y: p(ParamKind::Y),
            scale: p(ParamKind::Scale),
            rotation: p(ParamKind::Rotation),
            opacity: p(ParamKind::Opacity),
            crop_left: p(ParamKind::CropLeft),
            crop_top: p(ParamKind::CropTop),
            crop_right: p(ParamKind::CropRight),
            crop_bottom: p(ParamKind::CropBottom),
        }
    }
}

/// ค่าทุกตัว ณ เฟรมหนึ่ง
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransformAt {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    pub rotation: f64,
    pub opacity: f64,
    /// ซ้าย บน ขวา ล่าง เป็นร้อยละ
    pub crop: [f64; 4],
}

impl Transform {
    pub fn param(&self, kind: ParamKind) -> &Param {
        match kind {
            ParamKind::X => &self.x,
            ParamKind::Y => &self.y,
            ParamKind::Scale => &self.scale,
            ParamKind::Rotation => &self.rotation,
            ParamKind::Opacity => &self.opacity,
            ParamKind::CropLeft => &self.crop_left,
            ParamKind::CropTop => &self.crop_top,
            ParamKind::CropRight => &self.crop_right,
            ParamKind::CropBottom => &self.crop_bottom,
        }
    }

    pub fn param_mut(&mut self, kind: ParamKind) -> &mut Param {
        match kind {
            ParamKind::X => &mut self.x,
            ParamKind::Y => &mut self.y,
            ParamKind::Scale => &mut self.scale,
            ParamKind::Rotation => &mut self.rotation,
            ParamKind::Opacity => &mut self.opacity,
            ParamKind::CropLeft => &mut self.crop_left,
            ParamKind::CropTop => &mut self.crop_top,
            ParamKind::CropRight => &mut self.crop_right,
            ParamKind::CropBottom => &mut self.crop_bottom,
        }
    }

    /// ไม่ได้ปรับอะไรเลย ไฟล์โปรเจกต์จึงไม่ต้องเก็บ
    pub fn is_default(&self) -> bool {
        ParamKind::ALL
            .iter()
            .all(|&k| self.param(k).is(k.default_value()))
    }

    pub fn at(&self, frame: Frame) -> TransformAt {
        // ตัดสองด้านรวมกันเกือบทั้งภาพได้ แต่ไม่ถึง เพื่อให้ยังมีพื้นที่เหลือ
        let pair = |a: f64, b: f64| {
            let (a, b) = (a.max(0.0), b.max(0.0));
            let over = (a + b - 99.0).max(0.0) / 2.0;
            (a - over, b - over)
        };
        let (left, right) = pair(self.crop_left.at(frame), self.crop_right.at(frame));
        let (top, bottom) = pair(self.crop_top.at(frame), self.crop_bottom.at(frame));
        TransformAt {
            x: self.x.at(frame),
            y: self.y.at(frame),
            scale: self.scale.at(frame).max(0.0),
            rotation: self.rotation.at(frame),
            opacity: self.opacity.at(frame).clamp(0.0, 100.0),
            crop: [left, top, right, bottom],
        }
    }

    pub fn check(&self) -> bool {
        ParamKind::ALL
            .iter()
            .all(|&k| self.param(k).check(&k.range()))
    }

    /// เลื่อน Keyframe เมื่อต้นคลิปย้ายไป `by` เฟรมในเนื้อหา เช่นเมื่อตัดหัวคลิปหรือตัดแบ่ง
    /// Keyframe ที่ตกนอกคลิปยังเก็บไว้ ภาพที่เหลือจึงเหมือนเดิมทุกเฟรม และยืดคลิปกลับได้
    pub fn shifted(&self, by: Frame) -> Self {
        let mut next = self.clone();
        for kind in ParamKind::ALL {
            next.param_mut(kind).shift(by);
        }
        next
    }

    /// แปลงตำแหน่ง Keyframe เมื่ออัตราเฟรมของโปรเจกต์เปลี่ยน
    pub fn retimed(&self, convert: impl Fn(Frame) -> Frame) -> Self {
        let mut next = self.clone();
        for kind in ParamKind::ALL {
            next.param_mut(kind).retime(&convert);
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keyed(interpolation: Interpolation) -> Param {
        Param {
            value: 0.0,
            keyframes: vec![
                Keyframe {
                    frame: 10,
                    value: 0.0,
                    interpolation,
                },
                Keyframe {
                    frame: 20,
                    value: 100.0,
                    interpolation: Interpolation::Linear,
                },
            ],
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn every_interpolation_starts_and_ends_on_its_keyframes() {
        let all = [
            Interpolation::Linear,
            Interpolation::EaseIn,
            Interpolation::EaseOut,
            Interpolation::EaseInOut,
            Interpolation::Bezier {
                x1: 0.2,
                y1: 0.8,
                x2: 0.3,
                y2: 1.0,
            },
            Interpolation::Hold,
        ];
        for interpolation in all {
            let p = keyed(interpolation);
            assert!(close(p.at(10), 0.0), "{interpolation:?} start");
            assert!(close(p.at(20), 100.0), "{interpolation:?} end");
            // ก่อนและหลังช่วงค่าคงที่
            assert!(
                close(p.at(0), 0.0) && close(p.at(30), 100.0),
                "{interpolation:?} outside"
            );
        }
    }

    #[test]
    fn the_middle_follows_each_curve() {
        let middle = |i| keyed(i).at(15);
        assert!(close(middle(Interpolation::Linear), 50.0));
        // ค่อยๆ เริ่ม: ครึ่งเวลายังไม่ถึงครึ่งทาง
        let ease_in = middle(Interpolation::EaseIn);
        assert!((25.0..40.0).contains(&ease_in), "{ease_in}");
        let ease_out = middle(Interpolation::EaseOut);
        assert!(close(ease_in + ease_out, 100.0), "{ease_in} {ease_out}");
        // สมมาตร: กลางเวลาคือกลางทาง
        assert!(close(middle(Interpolation::EaseInOut), 50.0));
        // เส้นที่พุ่งขึ้นเร็ว
        let fast = middle(Interpolation::Bezier {
            x1: 0.2,
            y1: 0.8,
            x2: 0.3,
            y2: 1.0,
        });
        assert!(fast > 85.0, "{fast}");
        // ตรงเท่ากับ Linear
        assert!(close(
            middle(Interpolation::Bezier {
                x1: 1.0 / 3.0,
                y1: 1.0 / 3.0,
                x2: 2.0 / 3.0,
                y2: 2.0 / 3.0
            }),
            50.0
        ));
        assert!(close(middle(Interpolation::Hold), 0.0));
        assert!(close(keyed(Interpolation::Hold).at(19), 0.0));
    }

    #[test]
    fn ease_curves_match_css() {
        // ค่าอ้างอิงจากเส้นโค้งของ CSS ที่ x = 0.25
        let p = |i: Interpolation| i.progress(0.25);
        assert!(
            (p(Interpolation::EaseIn) - 0.0935).abs() < 0.001,
            "{}",
            p(Interpolation::EaseIn)
        );
        assert!(
            (p(Interpolation::EaseInOut) - 0.1291).abs() < 0.001,
            "{}",
            p(Interpolation::EaseInOut)
        );
    }

    #[test]
    fn without_keyframes_the_value_holds_and_defaults_are_not_saved() {
        let t = Transform::default();
        assert!(t.is_default());
        assert_eq!(t.at(1000).scale, 100.0);
        let json = serde_json::to_string(&t.x).unwrap_or_default();
        assert_eq!(json, r#"{"value":0.0}"#);
        // ไฟล์ที่มีบางค่าเท่านั้นเปิดได้
        let parsed: Transform =
            serde_json::from_str(r#"{"opacity":{"value":50}}"#).unwrap_or_default();
        assert_eq!(parsed.opacity.value, 50.0);
        assert_eq!(parsed.scale.value, 100.0);
    }

    #[test]
    fn crop_on_both_sides_never_covers_the_whole_picture() {
        let mut t = Transform::default();
        t.crop_left.value = 80.0;
        t.crop_right.value = 60.0;
        let [left, _, right, _] = t.at(0).crop;
        assert!(close(left + right, 99.0) && left > right);
    }

    #[test]
    fn trimming_the_start_keeps_the_picture_the_same() {
        let mut t = Transform {
            opacity: keyed(Interpolation::EaseInOut),
            ..Transform::default()
        };
        t.x.value = 30.0;
        let shifted = t.shifted(15);
        for frame in 0..40 {
            assert!(
                close(shifted.opacity.at(frame), t.opacity.at(frame + 15)),
                "{frame}"
            );
        }
        assert_eq!(shifted.opacity.keyframes[0].frame, -5);
        assert_eq!(shifted.x, t.x);
        assert!(shifted.check());
    }
}
