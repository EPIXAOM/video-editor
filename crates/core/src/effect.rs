//! Effect ของคลิปภาพ ทำงานเรียงตามลำดับใน `Clip::effects` ก่อนย้าย ย่อ และหมุนภาพ
//!
//! ทุก Effect มี "ความแรง" (intensity) ซึ่งเป็นสัดส่วนผสมกับภาพก่อนเข้า Effect และค่าหลักหนึ่งค่า
//! (ค่าแรกใน [`EffectSpec::params`]) ค่าที่เป็นตัวเลขมี Keyframe ได้เหมือน Transform
//! ส่วนค่าที่เป็นตัวเลือกเก็บเป็นลำดับของตัวเลือก และไม่มี Keyframe

use crate::color::{CurvePoint, curve_ok};
use crate::timeline::Frame;
use crate::transform::{Interpolation, Param};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;
use uuid::Uuid;

pub type EffectId = Uuid;

/// ชื่อของความแรง ใช้กับทุก Effect
pub const INTENSITY: &str = "intensity";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum EffectKind {
    Blur,
    Sharpen,
    Glow,
    Shadow,
    Wave,
    Noise,
    Grain,
    Vignette,
    BasicColor,
    Pixelate,
    Posterize,
    Flip,
    Mirror,
    /// Color Grading ทั้งชุด ดู [`crate::color`]
    Grade,
}

/// หมวดตาม §9.1 ความเร็ว (Speed Effects) เป็นค่าของคลิป ไม่อยู่ในรายการนี้
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum EffectCategory {
    Blur,
    Sharpen,
    Glow,
    Shadow,
    Distortion,
    Noise,
    Grain,
    Vignette,
    BasicColor,
    Grade,
    Stylize,
    Transform,
}

/// คำอธิบายค่าหนึ่งค่า หน้าจอสร้างช่องปรับจากคำอธิบายนี้
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ParamSpec {
    pub key: &'static str,
    pub label: &'static str,
    /// หน่วยที่แสดงหลังช่อง เช่น px, %, °
    pub unit: &'static str,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    /// ขนาดการเปลี่ยนต่อหนึ่งขั้นเมื่อลากหรือกดลูกศร
    pub step: f64,
    /// ค่าเป็นพิกเซลของ Project ภาพที่เล็กกว่า Project (Preview) จึงย่อค่าตาม
    pub pixels: bool,
    /// ถ้ามี ค่าคือลำดับของตัวเลือก ไม่มี Keyframe
    pub choices: Vec<&'static str>,
}

impl ParamSpec {
    pub(crate) const fn number(
        key: &'static str,
        label: &'static str,
        unit: &'static str,
        (min, max, default): (f64, f64, f64),
        step: f64,
    ) -> Self {
        Self {
            key,
            label,
            unit,
            min,
            max,
            default,
            step,
            pixels: false,
            choices: Vec::new(),
        }
    }

    pub(crate) const fn px(mut self) -> Self {
        self.pixels = true;
        self
    }

    pub(crate) fn choice(key: &'static str, label: &'static str, choices: &[&'static str]) -> Self {
        Self {
            key,
            label,
            unit: "",
            min: 0.0,
            max: (choices.len() - 1) as f64,
            default: 0.0,
            step: 1.0,
            pixels: false,
            choices: choices.to_vec(),
        }
    }

    pub fn is_choice(&self) -> bool {
        !self.choices.is_empty()
    }

    pub fn range(&self) -> std::ops::RangeInclusive<f64> {
        self.min..=self.max
    }

    fn intensity() -> Self {
        Self::number(INTENSITY, "ความแรง", "%", (0.0, 100.0, 100.0), 1.0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct EffectSpec {
    pub kind: EffectKind,
    pub label: &'static str,
    pub category: EffectCategory,
    pub description: &'static str,
    /// ค่าแรกคือค่าหลัก (Amount) ไม่รวมความแรง
    pub params: Vec<ParamSpec>,
}

impl EffectKind {
    pub const ALL: [Self; 14] = [
        Self::Blur,
        Self::Sharpen,
        Self::Glow,
        Self::Shadow,
        Self::Wave,
        Self::Noise,
        Self::Grain,
        Self::Vignette,
        Self::BasicColor,
        Self::Grade,
        Self::Pixelate,
        Self::Posterize,
        Self::Flip,
        Self::Mirror,
    ];

    pub fn spec(self) -> EffectSpec {
        use ParamSpec as P;
        let (label, category, description, params) = match self {
            Self::Blur => (
                "เบลอ",
                EffectCategory::Blur,
                "ทำให้ภาพนุ่มและไม่คม",
                vec![
                    P::number("radius", "รัศมี", "px", (0.0, 200.0, 10.0), 0.5).px(),
                    P::choice("direction", "ทิศทาง", &["ทุกทิศ", "แนวนอน", "แนวตั้ง"]),
                ],
            ),
            Self::Sharpen => (
                "เพิ่มความคม",
                EffectCategory::Sharpen,
                "เน้นขอบของวัตถุให้ชัดขึ้น",
                vec![
                    P::number("amount", "ความคม", "%", (0.0, 300.0, 100.0), 1.0),
                    P::number("radius", "รัศมี", "px", (0.5, 20.0, 2.0), 0.1).px(),
                ],
            ),
            Self::Glow => (
                "เรืองแสง",
                EffectCategory::Glow,
                "ส่วนที่สว่างฟุ้งออกรอบตัว",
                vec![
                    P::number("strength", "ความสว่างของแสง", "%", (0.0, 300.0, 100.0), 1.0),
                    P::number(
                        "threshold",
                        "เริ่มเรืองแสงที่ความสว่าง",
                        "%",
                        (0.0, 100.0, 70.0),
                        1.0,
                    ),
                    P::number("radius", "รัศมี", "px", (1.0, 200.0, 20.0), 0.5).px(),
                ],
            ),
            Self::Shadow => (
                "เงา",
                EffectCategory::Shadow,
                "เงาสีดำใต้ภาพ เห็นชัดเมื่อย่อภาพหรือภาพมีส่วนโปร่งใส",
                vec![
                    P::number("opacity", "ความเข้มของเงา", "%", (0.0, 100.0, 60.0), 1.0),
                    P::number("distance", "ระยะ", "px", (0.0, 500.0, 20.0), 1.0).px(),
                    P::number("angle", "มุม", "°", (-180.0, 180.0, 135.0), 1.0),
                    P::number("softness", "ความนุ่ม", "px", (0.0, 200.0, 15.0), 0.5).px(),
                ],
            ),
            Self::Wave => (
                "คลื่น",
                EffectCategory::Distortion,
                "บิดภาพเป็นลอนคลื่น",
                vec![
                    P::number("amplitude", "ความสูงคลื่น", "px", (0.0, 200.0, 10.0), 0.5).px(),
                    P::number("wavelength", "ความยาวคลื่น", "px", (10.0, 2000.0, 120.0), 1.0).px(),
                    P::number("speed", "ความเร็ว", "รอบ/วินาที", (-10.0, 10.0, 1.0), 0.1),
                    P::choice("direction", "ทิศทาง", &["แนวนอน", "แนวตั้ง"]),
                ],
            ),
            Self::Noise => (
                "สัญญาณรบกวน",
                EffectCategory::Noise,
                "จุดสุ่มทั่วภาพ เปลี่ยนทุกเฟรม",
                vec![
                    P::number("amount", "ปริมาณ", "%", (0.0, 100.0, 20.0), 1.0),
                    P::choice("color", "สี", &["ขาวดำ", "หลายสี"]),
                ],
            ),
            Self::Grain => (
                "เกรนฟิล์ม",
                EffectCategory::Grain,
                "เม็ดเกรนแบบฟิล์ม เห็นชัดในส่วนกลางของความสว่าง",
                vec![
                    P::number("amount", "ปริมาณ", "%", (0.0, 100.0, 30.0), 1.0),
                    P::number("size", "ขนาดเม็ด", "px", (1.0, 8.0, 1.5), 0.1).px(),
                ],
            ),
            Self::Vignette => (
                "ขอบมืด",
                EffectCategory::Vignette,
                "มุมและขอบภาพมืดลง",
                vec![
                    P::number("amount", "ความมืด", "%", (0.0, 100.0, 50.0), 1.0),
                    P::number("size", "ขนาดส่วนสว่างตรงกลาง", "%", (0.0, 100.0, 60.0), 1.0),
                    P::number("softness", "ความนุ่มของขอบ", "%", (1.0, 100.0, 50.0), 1.0),
                ],
            ),
            Self::BasicColor => (
                "ปรับสีพื้นฐาน",
                EffectCategory::BasicColor,
                "ความสว่าง ความต่างสี และความอิ่มสี",
                vec![
                    P::number("brightness", "ความสว่าง", "", (-100.0, 100.0, 0.0), 1.0),
                    P::number("contrast", "ความต่างสี", "", (-100.0, 100.0, 0.0), 1.0),
                    P::number("saturation", "ความอิ่มสี", "", (-100.0, 100.0, 0.0), 1.0),
                ],
            ),
            Self::Grade => (
                "Color",
                EffectCategory::Grade,
                "ปรับสีเต็มชุด ปรับค่าได้ในหน้า Color",
                crate::color::params(),
            ),
            Self::Pixelate => (
                "โมเสก",
                EffectCategory::Stylize,
                "แบ่งภาพเป็นช่องสี่เหลี่ยมสีเดียว",
                vec![P::number("size", "ขนาดช่อง", "px", (2.0, 200.0, 20.0), 1.0).px()],
            ),
            Self::Posterize => (
                "ลดระดับสี",
                EffectCategory::Stylize,
                "ใช้สีน้อยลงเหมือนภาพโปสเตอร์",
                vec![P::number("levels", "จำนวนระดับ", "", (2.0, 32.0, 6.0), 1.0)],
            ),
            Self::Flip => (
                "พลิกภาพ",
                EffectCategory::Transform,
                "กลับภาพซ้ายขวาหรือบนล่าง",
                vec![P::choice(
                    "axis",
                    "พลิก",
                    &["ซ้ายเป็นขวา", "บนเป็นล่าง", "ทั้งสองแบบ"],
                )],
            ),
            Self::Mirror => (
                "กระจกเงา",
                EffectCategory::Transform,
                "ภาพครึ่งหนึ่งสะท้อนไปอีกด้าน",
                vec![
                    P::number("position", "ตำแหน่งกระจก", "%", (0.0, 100.0, 50.0), 1.0),
                    P::choice(
                        "side",
                        "ด้านที่ใช้",
                        &["ซ้ายไปขวา", "ขวาไปซ้าย", "บนลงล่าง", "ล่างขึ้นบน"],
                    ),
                ],
            ),
        };
        EffectSpec {
            kind: self,
            label,
            category,
            description,
            params,
        }
    }

    /// คำอธิบายของ `key` รวมความแรง
    pub fn param(self, key: &str) -> Option<ParamSpec> {
        if key == INTENSITY {
            return Some(ParamSpec::intensity());
        }
        self.spec().params.into_iter().find(|p| p.key == key)
    }
}

/// รายการ Effect ทั้งหมดสำหรับหน้าจอ เรียงตามหมวด
pub fn catalog() -> Vec<EffectSpec> {
    EffectKind::ALL.iter().map(|k| k.spec()).collect()
}

/// คำอธิบายของความแรง ใช้ร่วมกันทุก Effect
pub fn intensity_spec() -> ParamSpec {
    ParamSpec::intensity()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Effect {
    /// ไม่ซ้ำกันภายในคลิปเดียว
    #[ts(type = "string")]
    pub id: EffectId,
    pub kind: EffectKind,
    pub enabled: bool,
    /// ค่าที่ไม่มีในไฟล์ใช้ค่าเริ่มต้น
    pub params: BTreeMap<String, Param>,
    /// เส้นโค้งของ Color ชื่อตาม [`CURVES`](crate::color::CURVES) เส้นที่ไม่มีคือไม่เปลี่ยนภาพ
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[ts(as = "Option<BTreeMap<String, Vec<CurvePoint>>>", optional)]
    pub curves: BTreeMap<String, Vec<CurvePoint>>,
}

impl Effect {
    pub fn new(kind: EffectKind) -> Self {
        let params = std::iter::once(ParamSpec::intensity())
            .chain(kind.spec().params)
            .map(|p| (p.key.to_owned(), Param::new(p.default)))
            .collect();
        Self {
            id: Uuid::new_v4(),
            kind,
            enabled: true,
            params,
            curves: BTreeMap::new(),
        }
    }

    /// ค่า ณ เฟรม `frame` นับจากต้นคลิป ค่าที่ไม่รู้จักเป็น 0
    pub fn value(&self, key: &str, frame: Frame) -> f64 {
        match self.params.get(key) {
            Some(p) => p.at(frame),
            None => self.kind.param(key).map_or(0.0, |s| s.default),
        }
    }

    /// ตัวเลือกที่เลือกอยู่
    pub fn choice(&self, key: &str) -> usize {
        self.value(key, 0).round().max(0.0) as usize
    }

    /// สัดส่วน 0 ถึง 1 ของความแรง ณ เฟรมนั้น ถ้าปิดอยู่เป็น 0
    pub fn intensity(&self, frame: Frame) -> f64 {
        if self.enabled {
            (self.value(INTENSITY, frame) / 100.0).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// ค่าที่ปรับได้ สร้างด้วยค่าเริ่มต้นถ้ายังไม่มี คืน None ถ้า Effect นี้ไม่มีค่าชื่อนั้น
    pub fn param_mut(&mut self, key: &str) -> Option<(&mut Param, ParamSpec)> {
        let spec = self.kind.param(key)?;
        let param = self
            .params
            .entry(key.to_owned())
            .or_insert_with(|| Param::new(spec.default));
        Some((param, spec))
    }

    /// ค่าทุกตัวอยู่ในช่วง ไม่มีค่าที่ไม่รู้จัก และค่าที่เป็นตัวเลือกไม่มี Keyframe
    pub fn check(&self) -> bool {
        let curves = self
            .curves
            .iter()
            .all(|(name, points)| self.kind == EffectKind::Grade && curve_ok(name, points));
        curves
            && self.params.iter().all(|(key, param)| {
                self.kind.param(key).is_some_and(|spec| {
                    param.check(&spec.range())
                        && (!spec.is_choice()
                            || (param.keyframes.is_empty() && param.value.fract() == 0.0))
                })
            })
    }

    /// Keyframe ทุกตัวของทุกค่า
    pub fn params_mut(&mut self) -> impl Iterator<Item = &mut Param> {
        self.params.values_mut()
    }

    /// สำเนาที่ได้ id ใหม่ เช่นเมื่อใส่ Preset หรือวางลงคลิปอื่น
    pub fn renewed(&self) -> Self {
        Self {
            id: Uuid::new_v4(),
            ..self.clone()
        }
    }
}

/// ตั้งค่าตามกฎเดียวกับค่าภาพ: ถ้ามี Keyframe จะแก้หรือเพิ่ม Keyframe ที่ `at`
pub(crate) fn set_number(param: &mut Param, spec: &ParamSpec, value: f64, at: Frame) {
    if !value.is_finite() {
        return;
    }
    let value = value.clamp(spec.min, spec.max);
    if spec.is_choice() {
        param.value = value.round();
        param.keyframes.clear();
        return;
    }
    param.set_at(at, value);
}

/// วิธีเปลี่ยนค่าที่ใช้ได้ กันค่าที่ทำให้เส้นโค้งย้อนกลับ
pub(crate) fn valid_interpolation(interpolation: Interpolation) -> bool {
    match interpolation {
        Interpolation::Bezier { x1, y1, x2, y2 } => {
            [x1, x2].iter().all(|x| (0.0..=1.0).contains(x))
                && [y1, y2].iter().all(|y| (-2.0..=3.0).contains(y))
        }
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_effect_has_a_main_value_and_sane_defaults() {
        for kind in EffectKind::ALL {
            let spec = kind.spec();
            assert!(!spec.params.is_empty(), "{kind:?}");
            let effect = Effect::new(kind);
            assert!(effect.check(), "{kind:?}");
            assert_eq!(effect.intensity(0), 1.0);
            for p in &spec.params {
                assert!(p.range().contains(&p.default), "{kind:?} {}", p.key);
                assert_ne!(p.key, INTENSITY);
            }
            let keys: std::collections::HashSet<_> = spec.params.iter().map(|p| p.key).collect();
            assert_eq!(keys.len(), spec.params.len(), "{kind:?} has repeated keys");
        }
    }

    #[test]
    fn check_rejects_unknown_out_of_range_and_animated_choices() {
        let mut blur = Effect::new(EffectKind::Blur);
        blur.params.insert("unknown".into(), Param::new(1.0));
        assert!(!blur.check());
        let mut blur = Effect::new(EffectKind::Blur);
        blur.params.get_mut("radius").unwrap().value = 900.0;
        assert!(!blur.check());
        let mut blur = Effect::new(EffectKind::Blur);
        blur.params.get_mut("direction").unwrap().value = 1.5;
        assert!(!blur.check());
        // ค่าที่ไม่มีในไฟล์ใช้ค่าเริ่มต้น
        let mut blur = Effect::new(EffectKind::Blur);
        blur.params.remove("radius");
        assert!(blur.check());
        assert_eq!(blur.value("radius", 0), 10.0);
    }

    #[test]
    fn a_disabled_effect_has_no_strength() {
        let mut glow = Effect::new(EffectKind::Glow);
        glow.enabled = false;
        assert_eq!(glow.intensity(0), 0.0);
    }

    #[test]
    fn choices_snap_and_never_animate() {
        let mut flip = Effect::new(EffectKind::Flip);
        let (param, spec) = flip.param_mut("axis").unwrap();
        set_number(param, &spec, 1.6, 0);
        assert_eq!(flip.choice("axis"), 2);
        let (param, spec) = flip.param_mut("axis").unwrap();
        set_number(param, &spec, 9.0, 0);
        assert_eq!(flip.choice("axis"), 2);
        assert!(flip.check());
    }
}
