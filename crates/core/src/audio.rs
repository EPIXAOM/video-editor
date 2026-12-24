//! Filter เสียงของ track และของ Master ทำงานเรียงตามลำดับ
//!
//! ที่นี่มีเฉพาะค่าและคำอธิบาย ตัวประมวลผลอยู่ใน crate `ve-audio`
//! หน้าจอสร้างช่องปรับจากคำอธิบายเดียวกับที่ใช้ตรวจค่า

use crate::effect::ParamSpec;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;
use uuid::Uuid;

pub type FilterId = Uuid;

/// ช่วงระดับเสียงของ track, Master และคลิป เป็น dB ค่าต่ำสุดคือเงียบสนิท
pub const GAIN_RANGE: std::ops::RangeInclusive<f32> = -60.0..=12.0;
/// Gain ก่อนเข้า Filter เป็น dB
pub const INPUT_RANGE: std::ops::RangeInclusive<f32> = -30.0..=30.0;
/// ซ้ายสุดถึงขวาสุด
pub const PAN_RANGE: std::ops::RangeInclusive<f32> = -100.0..=100.0;
/// กันไฟล์ผิดปกติ ใช้จริงไม่กี่ตัว
pub const MAX_FILTERS: usize = 32;

/// ตัวคูณของระดับเสียง ปรับลงสุดแล้วเงียบสนิท
pub fn gain_of(db: f32) -> f32 {
    if db <= *GAIN_RANGE.start() {
        0.0
    } else {
        10f32.powf(db / 20.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum FilterKind {
    NoiseGate,
    NoiseSuppression,
    Expander,
    Compressor,
    Limiter,
    Equalizer,
    Gain,
    HighPass,
    LowPass,
    DeEsser,
    Reverb,
    Delay,
}

/// ค่าสำเร็จรูปของ Filter หนึ่งตัว
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct FilterPreset {
    pub label: &'static str,
    /// ค่าที่ไม่ระบุกลับเป็นค่าเริ่มต้น
    pub values: Vec<(&'static str, f64)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct FilterSpec {
    pub kind: FilterKind,
    pub label: &'static str,
    pub description: &'static str,
    pub params: Vec<ParamSpec>,
    pub presets: Vec<FilterPreset>,
}

impl FilterKind {
    pub const ALL: [Self; 12] = [
        Self::NoiseGate,
        Self::NoiseSuppression,
        Self::Expander,
        Self::Compressor,
        Self::Limiter,
        Self::Equalizer,
        Self::Gain,
        Self::HighPass,
        Self::LowPass,
        Self::DeEsser,
        Self::Reverb,
        Self::Delay,
    ];

    pub fn spec(self) -> FilterSpec {
        let n = ParamSpec::number;
        let ms = |key, label, range| n(key, label, "ms", range, 1.0);
        let db = |key, label, range| n(key, label, "dB", range, 0.5);
        let hz = |key, label, range| n(key, label, "Hz", range, 1.0);
        let percent = |key, label, default| n(key, label, "%", (0.0, 100.0, default), 1.0);
        let slope = || ParamSpec::choice("slope", "ความชัน", &["12 dB/Oct", "24 dB/Oct"]);
        let (label, description, params, presets): (_, _, _, Vec<(_, Vec<_>)>) = match self {
            Self::NoiseGate => (
                "Noise Gate",
                "ปิดเสียงช่วงที่เบากว่าเกณฑ์ เช่นเสียงห้องตอนไม่ได้พูด",
                vec![
                    db("threshold", "เปิดเมื่อดังกว่า", (-80.0, 0.0, -40.0)),
                    db("hysteresis", "ปิดเมื่อเบากว่านั้นอีก", (0.0, 24.0, 6.0)),
                    db("reduction", "ลดเสียงเมื่อปิด", (0.0, 100.0, 80.0)),
                    n("attack", "Attack", "ms", (0.1, 100.0, 3.0), 0.1),
                    ms("hold", "Hold", (0.0, 2000.0, 200.0)),
                    ms("release", "Release", (1.0, 2000.0, 150.0)),
                ],
                vec![
                    ("เสียงห้องเบา ๆ", vec![("threshold", -50.0)]),
                    (
                        "พัดลมและคีย์บอร์ด",
                        vec![("threshold", -38.0), ("release", 100.0)],
                    ),
                    ("ลดแบบนุ่มนวล", vec![("reduction", 18.0), ("release", 300.0)]),
                ],
            ),
            Self::NoiseSuppression => (
                "Noise Suppression",
                "แยกเสียงพูดออกจากเสียงรบกวน เหมาะกับเสียงพูด ไม่เหมาะกับเพลง",
                vec![percent("amount", "ปริมาณ", 100.0)],
                vec![
                    ("เบา", vec![("amount", 50.0)]),
                    ("กลาง", vec![("amount", 80.0)]),
                    ("เต็มที่", vec![("amount", 100.0)]),
                ],
            ),
            Self::Expander => (
                "Expander",
                "ทำให้ช่วงที่เบาเบาลงอีก นุ่มนวลกว่า Noise Gate",
                vec![
                    db("threshold", "Threshold", (-80.0, 0.0, -40.0)),
                    n("ratio", "Ratio", ":1", (1.0, 20.0, 2.0), 0.1),
                    db("range", "ลดได้มากสุด", (0.0, 80.0, 24.0)),
                    n("attack", "Attack", "ms", (0.1, 100.0, 5.0), 0.1),
                    ms("release", "Release", (1.0, 2000.0, 150.0)),
                ],
                vec![
                    ("นุ่มนวล", vec![("ratio", 1.5), ("range", 12.0)]),
                    ("ชัดเจน", vec![("ratio", 4.0), ("range", 40.0)]),
                ],
            ),
            Self::Compressor => (
                "Compressor",
                "ลดความต่างระหว่างเสียงดังกับเสียงเบา เสียงจึงสม่ำเสมอ",
                vec![
                    db("threshold", "Threshold", (-60.0, 0.0, -18.0)),
                    n("ratio", "Ratio", ":1", (1.0, 20.0, 3.0), 0.1),
                    n("attack", "Attack", "ms", (0.1, 200.0, 10.0), 0.1),
                    ms("release", "Release", (5.0, 2000.0, 150.0)),
                    db("makeup", "Makeup Gain", (0.0, 24.0, 0.0)),
                    db("knee", "ความนุ่มของ Threshold", (0.0, 24.0, 6.0)),
                ],
                vec![
                    (
                        "เสียงพูด",
                        vec![("threshold", -20.0), ("ratio", 3.0), ("makeup", 4.0)],
                    ),
                    (
                        "คุมเสียงแรง ๆ",
                        vec![
                            ("threshold", -24.0),
                            ("ratio", 8.0),
                            ("attack", 3.0),
                            ("makeup", 7.0),
                        ],
                    ),
                    (
                        "เพลงแบบบาง ๆ",
                        vec![
                            ("threshold", -14.0),
                            ("ratio", 1.8),
                            ("attack", 30.0),
                            ("release", 250.0),
                            ("makeup", 1.5),
                        ],
                    ),
                ],
            ),
            Self::Limiter => (
                "Limiter",
                "กันเสียงไม่ให้ดังเกินเพดาน ควรอยู่ท้ายสุด",
                vec![
                    db("ceiling", "เพดาน", (-24.0, 0.0, -1.0)),
                    ms("release", "Release", (1.0, 1000.0, 100.0)),
                ],
                vec![
                    ("กันเสียงแตก", vec![("ceiling", -1.0)]),
                    ("เผื่อสำหรับเว็บ", vec![("ceiling", -2.0), ("release", 150.0)]),
                ],
            ),
            Self::Equalizer => (
                "Equalizer",
                "เพิ่มหรือลดเสียงทุ้ม กลาง และแหลม",
                vec![
                    hz("lowFrequency", "ความถี่เสียงทุ้ม", (20.0, 1000.0, 120.0)),
                    db("lowGain", "เสียงทุ้ม", (-24.0, 24.0, 0.0)),
                    n("lowQ", "Q เสียงทุ้ม", "", (0.1, 2.0, 0.7), 0.05),
                    hz("midFrequency", "ความถี่เสียงกลาง", (100.0, 10_000.0, 1000.0)),
                    db("midGain", "เสียงกลาง", (-24.0, 24.0, 0.0)),
                    n("midQ", "Q เสียงกลาง", "", (0.1, 10.0, 1.0), 0.05),
                    hz("highFrequency", "ความถี่เสียงแหลม", (1000.0, 20_000.0, 8000.0)),
                    db("highGain", "เสียงแหลม", (-24.0, 24.0, 0.0)),
                    n("highQ", "Q เสียงแหลม", "", (0.1, 2.0, 0.7), 0.05),
                ],
                vec![
                    (
                        "พูดชัดขึ้น",
                        vec![
                            ("lowFrequency", 200.0),
                            ("lowGain", -3.0),
                            ("midFrequency", 3000.0),
                            ("midGain", 3.0),
                            ("highGain", 2.0),
                        ],
                    ),
                    (
                        "เสียงอุ่น",
                        vec![
                            ("lowFrequency", 180.0),
                            ("lowGain", 3.0),
                            ("highFrequency", 7000.0),
                            ("highGain", -2.0),
                        ],
                    ),
                    (
                        "ทุ้มและแหลมเด่น",
                        vec![
                            ("lowFrequency", 90.0),
                            ("lowGain", 4.0),
                            ("midGain", -2.0),
                            ("highFrequency", 10_000.0),
                            ("highGain", 4.0),
                        ],
                    ),
                    (
                        "เสียงโทรศัพท์",
                        vec![
                            ("lowFrequency", 500.0),
                            ("lowGain", -24.0),
                            ("midFrequency", 1800.0),
                            ("midGain", 6.0),
                            ("highFrequency", 3500.0),
                            ("highGain", -24.0),
                        ],
                    ),
                ],
            ),
            Self::Gain => (
                "Gain",
                "เพิ่มหรือลดความดังตรงจุดนี้ของลำดับ",
                vec![db("gain", "Gain", (-60.0, 30.0, 0.0))],
                vec![
                    ("ดังขึ้นสองเท่า", vec![("gain", 6.0)]),
                    ("เบาลงครึ่งหนึ่ง", vec![("gain", -6.0)]),
                ],
            ),
            Self::HighPass => (
                "High Pass Filter",
                "ตัดเสียงต่ำออก เช่นเสียงแอร์ เสียงลม และเสียงกระแทกโต๊ะ",
                vec![hz("frequency", "ตัดต่ำกว่า", (20.0, 2000.0, 80.0)), slope()],
                vec![
                    ("เสียงพูด", vec![("frequency", 80.0)]),
                    ("ตัดเสียงลม", vec![("frequency", 150.0), ("slope", 1.0)]),
                ],
            ),
            Self::LowPass => (
                "Low Pass Filter",
                "ตัดเสียงสูงออก เช่นเสียงซ่า",
                vec![
                    hz("frequency", "ตัดสูงกว่า", (200.0, 20_000.0, 12_000.0)),
                    slope(),
                ],
                vec![
                    ("ลดเสียงซ่า", vec![("frequency", 10_000.0)]),
                    ("เสียงจากอีกห้อง", vec![("frequency", 700.0), ("slope", 1.0)]),
                ],
            ),
            Self::DeEsser => (
                "De-esser",
                "ลดเสียง ซ ส ช ที่แหลมบาดหู",
                vec![
                    hz("frequency", "เริ่มที่ความถี่", (2000.0, 12_000.0, 6000.0)),
                    db("threshold", "Threshold", (-60.0, 0.0, -30.0)),
                    db("reduction", "ลดได้มากสุด", (0.0, 24.0, 8.0)),
                ],
                vec![
                    ("เบา", vec![("reduction", 4.0)]),
                    ("แรง", vec![("threshold", -36.0), ("reduction", 14.0)]),
                ],
            ),
            Self::Reverb => (
                "Reverb",
                "เสียงก้องเหมือนอยู่ในห้อง",
                vec![
                    percent("mix", "ปริมาณเสียงก้อง", 25.0),
                    percent("size", "ขนาดห้อง", 50.0),
                    percent("damping", "ดูดซับเสียงแหลม", 50.0),
                    ms("preDelay", "เริ่มก้องช้าลง", (0.0, 200.0, 10.0)),
                ],
                vec![
                    (
                        "ห้องเล็ก",
                        vec![("mix", 15.0), ("size", 20.0), ("damping", 60.0)],
                    ),
                    (
                        "ห้องประชุม",
                        vec![("mix", 25.0), ("size", 60.0), ("preDelay", 20.0)],
                    ),
                    (
                        "โถงใหญ่",
                        vec![
                            ("mix", 35.0),
                            ("size", 90.0),
                            ("damping", 30.0),
                            ("preDelay", 40.0),
                        ],
                    ),
                ],
            ),
            Self::Delay => (
                "Delay",
                "เสียงสะท้อนตามหลังเป็นจังหวะ",
                vec![
                    ms("time", "เวลา", (1.0, 2000.0, 300.0)),
                    n("feedback", "สะท้อนซ้ำ", "%", (0.0, 90.0, 35.0), 1.0),
                    percent("mix", "ปริมาณเสียงสะท้อน", 30.0),
                    ParamSpec::choice("mode", "รูปแบบ", &["ปกติ", "สลับซ้ายขวา"]),
                ],
                vec![
                    (
                        "สะท้อนสั้น",
                        vec![("time", 90.0), ("feedback", 10.0), ("mix", 25.0)],
                    ),
                    (
                        "ก้องหุบเขา",
                        vec![("time", 500.0), ("feedback", 55.0), ("mix", 35.0)],
                    ),
                    ("สลับซ้ายขวา", vec![("mode", 1.0)]),
                ],
            ),
        };
        FilterSpec {
            kind: self,
            label,
            description,
            params,
            presets: presets
                .into_iter()
                .map(|(label, values)| FilterPreset { label, values })
                .collect(),
        }
    }

    pub fn param(self, key: &str) -> Option<ParamSpec> {
        self.spec().params.into_iter().find(|p| p.key == key)
    }
}

pub fn catalog() -> Vec<FilterSpec> {
    FilterKind::ALL.iter().map(|k| k.spec()).collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export, rename = "AudioFilter")]
#[serde(rename_all = "camelCase")]
pub struct Filter {
    /// ไม่ซ้ำกันภายใน track เดียว
    #[ts(type = "string")]
    pub id: FilterId,
    pub kind: FilterKind,
    pub enabled: bool,
    /// ค่าที่ไม่มีในไฟล์ใช้ค่าเริ่มต้น
    #[serde(default)]
    #[ts(as = "BTreeMap<String, f64>")]
    pub params: BTreeMap<String, f64>,
}

impl Filter {
    pub fn new(kind: FilterKind) -> Self {
        let params = kind.spec().params.into_iter();
        Self {
            id: Uuid::new_v4(),
            kind,
            enabled: true,
            params: params.map(|p| (p.key.to_owned(), p.default)).collect(),
        }
    }

    pub fn with(kind: FilterKind, values: &[(&str, f64)]) -> Self {
        let mut filter = Self::new(kind);
        for (key, value) in values {
            filter.set(key, *value);
        }
        filter
    }

    /// ค่าที่ไม่รู้จักเป็น 0
    pub fn value(&self, key: &str) -> f64 {
        let default = || self.kind.param(key).map_or(0.0, |s| s.default);
        self.params.get(key).copied().unwrap_or_else(default)
    }

    pub fn choice(&self, key: &str) -> usize {
        self.value(key).round().max(0.0) as usize
    }

    /// คืน false ถ้าไม่มีค่าชื่อนั้น ค่านอกช่วงถูกจำกัด
    pub fn set(&mut self, key: &str, value: f64) -> bool {
        let Some(spec) = self.kind.param(key) else {
            return false;
        };
        if value.is_finite() {
            let value = value.clamp(spec.min, spec.max);
            let value = if spec.is_choice() {
                value.round()
            } else {
                value
            };
            self.params.insert(key.to_owned(), value);
        }
        true
    }

    pub fn check(&self) -> bool {
        self.params.iter().all(|(key, value)| {
            self.kind.param(key).is_some_and(|spec| {
                spec.range().contains(value) && (!spec.is_choice() || value.fract() == 0.0)
            })
        })
    }

    /// สำเนาที่ได้ id ใหม่ เช่นเมื่อใส่ Preset
    pub fn renewed(&self) -> Self {
        Self {
            id: Uuid::new_v4(),
            ..self.clone()
        }
    }
}

/// ทุกตัวถูกต้อง id ไม่ซ้ำ และไม่มากเกินไป
pub fn filters_ok(filters: &[Filter]) -> bool {
    let mut ids = std::collections::HashSet::new();
    filters.len() <= MAX_FILTERS && filters.iter().all(|f| f.check() && ids.insert(f.id))
}

/// เสียงรวมทุก track ก่อนออกลำโพงหรือเข้ารหัส
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(default, rename_all = "camelCase")]
pub struct Master {
    pub gain_db: f32,
    pub filters: Vec<Filter>,
}

/// ชุด Filter สำเร็จรูปของทั้ง track
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ChainPreset {
    pub label: &'static str,
    pub description: &'static str,
    pub filters: Vec<Filter>,
}

/// Preset 6 ชุดตาม §11.4 ทุกชุดที่เพิ่มความดังจบด้วย Limiter
pub fn chain_presets() -> Vec<ChainPreset> {
    use FilterKind as K;
    let f = Filter::with;
    let limit = |ceiling| f(K::Limiter, &[("ceiling", ceiling)]);
    let press = |threshold, ratio, attack, release, makeup| {
        let values = [
            ("threshold", threshold),
            ("ratio", ratio),
            ("attack", attack),
            ("release", release),
            ("makeup", makeup),
        ];
        f(K::Compressor, &values)
    };
    let eq = |low: (f64, f64), mid: (f64, f64), high: (f64, f64)| {
        let values = [
            ("lowFrequency", low.0),
            ("lowGain", low.1),
            ("midFrequency", mid.0),
            ("midGain", mid.1),
            ("highFrequency", high.0),
            ("highGain", high.1),
        ];
        f(K::Equalizer, &values)
    };
    let cut = |frequency| f(K::HighPass, &[("frequency", frequency)]);
    let clean = |amount| f(K::NoiseSuppression, &[("amount", amount)]);
    let preset = |label, description, filters| ChainPreset {
        label,
        description,
        filters,
    };
    vec![
        preset(
            "Voice Clear",
            "เสียงพูดใส ชัด และดังสม่ำเสมอ",
            vec![
                cut(80.0),
                clean(70.0),
                eq((200.0, -2.0), (3000.0, 3.0), (8000.0, 2.0)),
                press(-20.0, 3.0, 10.0, 150.0, 4.0),
                f(K::DeEsser, &[]),
                limit(-1.0),
            ],
        ),
        preset(
            "Voice Gaming",
            "ตัดเสียงคีย์บอร์ดและเสียงห้อง เสียงพูดเด่นเหนือเสียงเกม",
            vec![
                cut(100.0),
                clean(100.0),
                f(K::NoiseGate, &[("threshold", -45.0)]),
                eq((200.0, -3.0), (3500.0, 4.0), (9000.0, 1.0)),
                press(-22.0, 4.0, 5.0, 120.0, 6.0),
                limit(-1.0),
            ],
        ),
        preset(
            "Podcast",
            "เสียงพูดอุ่น ฟังสบายนาน ๆ",
            vec![
                cut(70.0),
                clean(60.0),
                eq((150.0, 2.0), (400.0, -2.0), (9000.0, 1.5)),
                press(-22.0, 3.0, 8.0, 200.0, 5.0),
                f(K::DeEsser, &[("reduction", 6.0)]),
                limit(-1.0),
            ],
        ),
        preset(
            "Streaming",
            "เสียงพูดสด คุมความดังไม่ให้กระโดด",
            vec![
                clean(80.0),
                f(K::NoiseGate, &[("threshold", -48.0)]),
                press(-18.0, 4.0, 6.0, 120.0, 5.0),
                limit(-2.0),
            ],
        ),
        preset(
            "Noise Reduction",
            "ลดเสียงรบกวนอย่างเดียว ไม่เปลี่ยนความดังของเสียงพูด",
            vec![
                cut(80.0),
                clean(100.0),
                f(K::Expander, &[("threshold", -50.0)]),
            ],
        ),
        preset(
            "Music Enhancement",
            "เพลงมีทุ้มแหลมชัดขึ้นและแน่นขึ้น",
            vec![
                eq((90.0, 2.5), (900.0, -1.0), (10_000.0, 2.5)),
                press(-16.0, 2.0, 30.0, 250.0, 1.5),
                limit(-1.0),
            ],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_filter_and_preset_is_valid() {
        for kind in FilterKind::ALL {
            let spec = kind.spec();
            let filter = Filter::new(kind);
            assert!(filter.check(), "{kind:?}");
            assert!(
                !spec.params.is_empty() && spec.presets.len() >= 2,
                "{kind:?}"
            );
            for p in &spec.params {
                assert!(p.range().contains(&p.default), "{kind:?} {}", p.key);
            }
            for preset in spec.presets {
                for (key, value) in preset.values {
                    let spec = kind.param(key);
                    assert!(
                        spec.is_some_and(|s| s.range().contains(&value)),
                        "{kind:?} {key}"
                    );
                }
            }
        }
        let presets = chain_presets();
        assert_eq!(presets.len(), 6);
        for p in presets {
            assert!(filters_ok(&p.filters), "{}", p.label);
            for f in &p.filters {
                let same = Filter::with(f.kind, &[]);
                assert_eq!(
                    f.params.len(),
                    same.params.len(),
                    "{} {:?}",
                    p.label,
                    f.kind
                );
            }
        }
    }

    #[test]
    fn values_are_limited_and_checked() {
        let mut f = Filter::new(FilterKind::Compressor);
        assert!(f.set("ratio", 900.0));
        assert_eq!(f.value("ratio"), 20.0);
        assert!(!f.set("nope", 1.0));
        assert!(f.set("ratio", f64::NAN));
        assert_eq!(f.value("ratio"), 20.0);
        f.params.insert("ratio".into(), 900.0);
        assert!(!f.check());
        assert_eq!(gain_of(-60.0), 0.0);
        assert_eq!(gain_of(0.0), 1.0);
    }
}
