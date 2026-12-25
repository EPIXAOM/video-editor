//! ข้อความบน Timeline: เนื้อหา รูปแบบ Animation ต้นและท้ายคลิป และแบบสำเร็จรูป
//!
//! ค่าที่เป็นระยะเป็นพิกเซลของ Project ตำแหน่ง การหมุน และความทึบใช้ `Transform` ของคลิป

use crate::timeline::Frame;
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;
use ts_rs::TS;

/// มากับ Windows 10 และ 11 ทุกภาษา มีทั้งอักษรไทยและละติน
pub const FALLBACK_FONT: &str = "Leelawadee UI";
pub const MAX_CHARS: usize = 2000;

/// สีทึบ เก็บเป็น `#rrggbb`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Color(pub [u8; 3]);

impl From<Color> for String {
    fn from(Color([r, g, b]): Color) -> Self {
        format!("#{r:02x}{g:02x}{b:02x}")
    }
}

impl TryFrom<String> for Color {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let hex = text.strip_prefix('#');
        let hex = hex.filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()));
        let value = hex.and_then(|h| u32::from_str_radix(h, 16).ok());
        let [_, r, g, b] = value
            .ok_or_else(|| format!("bad colour {text}"))?
            .to_be_bytes();
        Ok(Self([r, g, b]))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Align {
    Left,
    Center,
    Right,
}

/// การเคลื่อนไหวตอนเข้า ตอนออกใช้แบบเดียวกันย้อนกลับ
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum TextMotion {
    None,
    Fade,
    /// เลื่อนขึ้นพร้อมจาง
    Up,
    Down,
    Left,
    Right,
    /// ขยายจากเล็กพร้อมจาง
    Pop,
    /// พิมพ์ทีละตัว
    Type,
}

/// สร้างทั้งชุดค่าเต็มและชุดที่ระบุเฉพาะค่าที่จะแก้จากรายการเดียว จึงไม่มีค่าที่ลืมใส่ฝั่งใดฝั่งหนึ่ง
macro_rules! text_values {
    ($($(#[$doc:meta])* $name:ident: $type:ty = $default:expr, $ts:literal, $optional:literal;)*) => {
        /// ข้อความพร้อมรูปแบบทั้งหมด ค่าที่ไม่มีในไฟล์ได้ค่าเริ่มต้น
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
        #[ts(export)]
        #[serde(rename_all = "camelCase", default)]
        pub struct Text {
            $($(#[$doc])* #[ts(as = $ts)] pub $name: $type,)*
        }

        impl Default for Text {
            fn default() -> Self {
                Self { $($name: $default,)* }
            }
        }

        /// ค่าที่จะแก้ ค่าที่ไม่ระบุคงเดิม
        #[derive(Debug, Clone, Default, PartialEq, Deserialize, TS)]
        #[ts(export)]
        #[serde(rename_all = "camelCase", default)]
        pub struct TextPatch {
            $(#[ts(optional, as = $optional)] pub $name: Option<$type>,)*
        }

        impl Text {
            /// ค่านอกช่วงถูกจำกัด
            pub fn patch(&mut self, patch: TextPatch) {
                $(if let Some(value) = patch.$name { self.$name = value; })*
                self.limit();
            }
        }
    };
}

text_values! {
    content: String = "ข้อความ".into(), "String", "Option<String>";
    /// ชื่อตระกูลฟอนต์ในเครื่อง ถ้าไม่มีจะวาดด้วย `FALLBACK_FONT` โดยค่านี้คงเดิม
    font: String = FALLBACK_FONT.into(), "String", "Option<String>";
    size: f64 = 96.0, "f64", "Option<f64>";
    color: Color = Color([255; 3]), "String", "Option<String>";
    bold: bool = false, "bool", "Option<bool>";
    italic: bool = false, "bool", "Option<bool>";
    align: Align = Align::Center, "Align", "Option<Align>";
    /// ร้อยละของระยะบรรทัดปกติของฟอนต์
    line_spacing: f64 = 100.0, "f64", "Option<f64>";
    /// ความกว้างที่ข้อความใช้ได้ก่อนขึ้นบรรทัดใหม่ เป็นร้อยละของความกว้างภาพ
    wrap: f64 = 90.0, "f64", "Option<f64>";
    /// 0 คือไม่มีขอบ
    outline_width: f64 = 0.0, "f64", "Option<f64>";
    outline_color: Color = Color([0; 3]), "String", "Option<String>";
    /// 0 คือไม่มีเงา
    shadow_opacity: f64 = 0.0, "f64", "Option<f64>";
    shadow_color: Color = Color([0; 3]), "String", "Option<String>";
    /// 0 คือขึ้นบน หมุนตามเข็มนาฬิกา 135 คือขวาล่าง
    shadow_angle: f64 = 135.0, "f64", "Option<f64>";
    shadow_distance: f64 = 6.0, "f64", "Option<f64>";
    shadow_softness: f64 = 6.0, "f64", "Option<f64>";
    /// 0 คือไม่มีพื้นหลัง
    background_opacity: f64 = 0.0, "f64", "Option<f64>";
    background_color: Color = Color([0; 3]), "String", "Option<String>";
    background_padding: f64 = 24.0, "f64", "Option<f64>";
    background_radius: f64 = 0.0, "f64", "Option<f64>";
    enter: TextMotion = TextMotion::None, "TextMotion", "Option<TextMotion>";
    /// เป็นเฟรม
    enter_duration: Frame = 15, "f64", "Option<f64>";
    exit: TextMotion = TextMotion::None, "TextMotion", "Option<TextMotion>";
    exit_duration: Frame = 15, "f64", "Option<f64>";
}

pub const DURATION_RANGE: RangeInclusive<Frame> = 1..=1200;

/// ภาพของข้อความ ณ เฟรมหนึ่ง เทียบกับตำแหน่งปกติ
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    pub opacity: f64,
    /// ระยะเลื่อนเป็นสัดส่วนของความสูงภาพ
    pub dx: f64,
    pub dy: f64,
    pub scale: f64,
    /// สัดส่วนของตัวอักษรที่พิมพ์แล้ว
    pub shown: f64,
}

impl Motion {
    pub const STILL: Self = Self {
        opacity: 1.0,
        dx: 0.0,
        dy: 0.0,
        scale: 1.0,
        shown: 1.0,
    };
}

/// ระยะที่เลื่อนเข้ามา เป็นสัดส่วนของความสูงภาพ
const TRAVEL: f64 = 0.08;

impl TextMotion {
    /// `p` 0 คือยังไม่เริ่มเข้า 1 คืออยู่ที่ปกติ
    fn at(self, p: f64) -> Motion {
        let p = p.clamp(0.0, 1.0);
        // พุ่งเข้าเร็วแล้วค่อยหยุด
        let left = (1.0 - p).powi(3);
        let mut m = Motion::STILL;
        if !matches!(self, Self::None | Self::Type) {
            m.opacity = p;
        }
        match self {
            Self::None | Self::Fade => {}
            Self::Up => m.dy = TRAVEL * left,
            Self::Down => m.dy = -TRAVEL * left,
            Self::Left => m.dx = TRAVEL * left,
            Self::Right => m.dx = -TRAVEL * left,
            Self::Pop => m.scale = 1.0 - 0.4 * left,
            Self::Type => m.shown = p,
        }
        m
    }
}

impl Text {
    /// (ค่า, ช่วง) ของทุกค่าที่เป็นตัวเลข
    fn numbers(&mut self) -> [(&mut f64, RangeInclusive<f64>); 11] {
        [
            (&mut self.size, 4.0..=2000.0),
            (&mut self.line_spacing, 50.0..=300.0),
            (&mut self.wrap, 5.0..=100.0),
            (&mut self.outline_width, 0.0..=100.0),
            (&mut self.shadow_opacity, 0.0..=100.0),
            (&mut self.shadow_angle, -360.0..=360.0),
            (&mut self.shadow_distance, 0.0..=500.0),
            (&mut self.shadow_softness, 0.0..=200.0),
            (&mut self.background_opacity, 0.0..=100.0),
            (&mut self.background_padding, 0.0..=500.0),
            (&mut self.background_radius, 0.0..=500.0),
        ]
    }

    /// จำกัดทุกค่าให้อยู่ในช่วง ค่าที่ไม่ใช่ตัวเลขกลับเป็นค่าเริ่มต้น
    fn limit(&mut self) {
        let mut fresh = Self::default();
        for ((value, range), (default, _)) in self.numbers().into_iter().zip(fresh.numbers()) {
            let wanted = if value.is_finite() { *value } else { *default };
            *value = wanted.clamp(*range.start(), *range.end());
        }
        for duration in [&mut self.enter_duration, &mut self.exit_duration] {
            *duration = (*duration).clamp(*DURATION_RANGE.start(), *DURATION_RANGE.end());
        }
        if self.content.chars().count() > MAX_CHARS {
            self.content = self.content.chars().take(MAX_CHARS).collect();
        }
        self.font = self.font.trim().chars().take(100).collect();
        if self.font.is_empty() {
            self.font = FALLBACK_FONT.into();
        }
    }

    pub fn check(&self) -> bool {
        let mut limited = self.clone();
        limited.limit();
        limited == *self
    }

    /// ย่อขยายทุกค่าที่เป็นพิกเซล เช่นเมื่อขนาดภาพของ Project เปลี่ยน
    #[must_use]
    pub fn scaled(&self, by: f64) -> Self {
        let mut next = self.clone();
        for value in [
            &mut next.size,
            &mut next.outline_width,
            &mut next.shadow_distance,
            &mut next.shadow_softness,
            &mut next.background_padding,
            &mut next.background_radius,
        ] {
            *value *= by;
        }
        next.limit();
        next
    }

    /// ภาพ ณ เฟรม `at` ของคลิปยาว `duration` ถ้าตอนเข้ากับออกยาวเกินคลิป ย่อทั้งคู่ตามสัดส่วน
    pub fn motion_at(&self, at: Frame, duration: Frame) -> Motion {
        let length = |motion, frames: Frame| match motion {
            TextMotion::None => 0.0,
            _ => frames as f64,
        };
        let (enter, exit) = (
            length(self.enter, self.enter_duration),
            length(self.exit, self.exit_duration),
        );
        let fit = (duration as f64 / (enter + exit).max(1.0)).min(1.0);
        // เฟรมแรกเริ่มเห็นแล้ว และเฟรมที่ครบความยาวคือภาพปกติ
        let progress = |frames: Frame, length: f64| (frames as f64 + 1.0) / (length * fit + 1.0);
        let first = self.enter.at(progress(at.max(0), enter));
        let last = self.exit.at(progress((duration - 1 - at).max(0), exit));
        Motion {
            opacity: first.opacity * last.opacity,
            dx: first.dx + last.dx,
            dy: first.dy + last.dy,
            scale: first.scale * last.scale,
            shown: first.shown.min(last.shown),
        }
    }
}

/// แบบสำเร็จรูป ค่าทั้งหมดคิดบนภาพสูง 1080
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TitlePreset {
    pub name: String,
    pub text: Text,
    /// ตำแหน่งห่างจากกึ่งกลางภาพ
    pub x: f64,
    pub y: f64,
    pub width: u32,
    pub height: u32,
}

impl TitlePreset {
    pub fn check(&self) -> bool {
        self.text.check()
            && self.width > 0
            && self.height > 0
            && self.x.is_finite()
            && self.y.is_finite()
    }

    /// แปลงให้ใช้กับภาพขนาดอื่น คืนข้อความและตำแหน่ง
    pub fn fitted(&self, width: u32, height: u32) -> (Text, f64, f64) {
        let by = f64::from(height) / f64::from(self.height);
        let across = f64::from(width) / f64::from(self.width);
        (
            // ภาพแนวตั้งแคบกว่ามาก ถ้าคิดจากความสูงอย่างเดียวตัวจะใหญ่เกินไป
            self.text.scaled(by.min(across)),
            self.x * across,
            self.y * by,
        )
    }
}

pub fn title_presets() -> Vec<TitlePreset> {
    let preset = |name: &str, y: f64, text: Text| TitlePreset {
        name: name.into(),
        text,
        x: 0.0,
        y,
        width: 1920,
        height: 1080,
    };
    let base = Text::default;
    let shadow = |opacity| Text {
        shadow_opacity: opacity,
        ..base()
    };
    vec![
        preset(
            "หัวเรื่อง",
            0.0,
            Text {
                content: "หัวเรื่อง".into(),
                size: 180.0,
                bold: true,
                enter: TextMotion::Pop,
                exit: TextMotion::Fade,
                shadow_distance: 8.0,
                shadow_softness: 12.0,
                ..shadow(60.0)
            },
        ),
        preset(
            "ชื่อผู้พูด",
            340.0,
            Text {
                content: "ชื่อ นามสกุล\nตำแหน่งหรือหน่วยงาน".into(),
                size: 56.0,
                align: Align::Left,
                background_opacity: 75.0,
                background_color: Color([0x17, 0x2a, 0x45]),
                background_padding: 28.0,
                background_radius: 8.0,
                enter: TextMotion::Right,
                exit: TextMotion::Fade,
                ..base()
            },
        ),
        preset(
            "คำบรรยาย",
            430.0,
            Text {
                content: "คำบรรยายใต้ภาพ".into(),
                size: 60.0,
                wrap: 80.0,
                outline_width: 4.0,
                ..base()
            },
        ),
        preset(
            "ป้ายข้อความ",
            -380.0,
            Text {
                content: "ข่าวสาร".into(),
                size: 64.0,
                bold: true,
                color: Color([0x17, 0x19, 0x1c]),
                background_opacity: 100.0,
                background_color: Color([0xff, 0xc8, 0x3d]),
                background_radius: 40.0,
                enter: TextMotion::Down,
                exit: TextMotion::Down,
                ..base()
            },
        ),
        preset(
            "ตัวเส้นขอบ",
            0.0,
            Text {
                content: "สนุกไปด้วยกัน".into(),
                size: 150.0,
                bold: true,
                color: Color([0xff, 0xe0, 0x4a]),
                outline_width: 12.0,
                outline_color: Color([0xd6, 0x2b, 0x4b]),
                enter: TextMotion::Pop,
                exit: TextMotion::Pop,
                ..base()
            },
        ),
        preset(
            "พิมพ์ดีด",
            0.0,
            Text {
                content: "กาลครั้งหนึ่งนานมาแล้ว...".into(),
                size: 88.0,
                enter: TextMotion::Type,
                enter_duration: 60,
                exit: TextMotion::Fade,
                ..shadow(50.0)
            },
        ),
        preset(
            "เครดิต",
            0.0,
            Text {
                content: "กำกับโดย\nชื่อ นามสกุล\n\nตัดต่อโดย\nชื่อ นามสกุล".into(),
                size: 64.0,
                line_spacing: 120.0,
                // ขึ้นมาแล้วเลื่อนขึ้นต่อจนพ้นไป
                enter: TextMotion::Up,
                exit: TextMotion::Down,
                enter_duration: 30,
                exit_duration: 30,
                ..base()
            },
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_written_as_hex() {
        assert_eq!(String::from(Color([255, 8, 160])), "#ff08a0");
        assert_eq!(
            Color::try_from("#Ff08a0".to_owned()),
            Ok(Color([255, 8, 160]))
        );
        for bad in ["ff08a0", "#ff08a", "#ff08a0f", "#gg08a0", "#+f08a0", "#ก"] {
            assert!(Color::try_from(bad.to_owned()).is_err(), "{bad}");
        }
    }

    #[test]
    fn values_are_limited() {
        let mut text = Text::default();
        text.patch(TextPatch {
            size: Some(1e9),
            outline_width: Some(-4.0),
            line_spacing: Some(f64::NAN),
            content: Some("ก".repeat(MAX_CHARS + 5)),
            font: Some("  ".into()),
            enter_duration: Some(0),
            ..TextPatch::default()
        });
        assert!(text.check());
        assert_eq!((text.size, text.outline_width), (2000.0, 0.0));
        assert_eq!((text.line_spacing, text.enter_duration), (100.0, 1));
        assert_eq!(text.content.chars().count(), MAX_CHARS);
        assert_eq!(text.font, FALLBACK_FONT);
        assert_eq!(text.color, Color([255; 3]), "values not named stay");
    }

    #[test]
    fn motion_starts_and_ends_away_and_rests_in_the_middle() {
        for kind in [
            TextMotion::Fade,
            TextMotion::Up,
            TextMotion::Down,
            TextMotion::Left,
            TextMotion::Right,
            TextMotion::Pop,
            TextMotion::Type,
        ] {
            let text = Text {
                enter: kind,
                exit: kind,
                enter_duration: 10,
                exit_duration: 20,
                ..Text::default()
            };
            assert_ne!(text.motion_at(0, 100), Motion::STILL, "{kind:?}");
            assert_ne!(text.motion_at(9, 100), Motion::STILL, "{kind:?}");
            for at in 10..=79 {
                assert_eq!(text.motion_at(at, 100), Motion::STILL, "{kind:?} {at}");
            }
            assert_ne!(text.motion_at(80, 100), Motion::STILL, "{kind:?}");
            // คลิปสั้นกว่าตอนเข้ากับออกรวมกัน ยังเห็นข้อความเต็มที่สุดตรงรอยต่อ
            let best = (0..9).map(|f| text.motion_at(f, 9));
            let best = best.map(|m| m.opacity * m.shown).fold(0.0, f64::max);
            assert!(best > 0.7, "{kind:?}: {best}");
        }
        let still = Text::default();
        assert!((0..5).all(|f| still.motion_at(f, 5) == Motion::STILL));
    }

    #[test]
    fn built_in_titles_are_valid_at_every_size() {
        for preset in title_presets() {
            assert!(preset.check(), "{}", preset.name);
            for (w, h) in [(1920, 1080), (3840, 2160), (1080, 1920), (320, 240)] {
                let (text, ..) = preset.fitted(w, h);
                assert!(text.check(), "{} {w}x{h}", preset.name);
            }
        }
        let (text, _, y) = title_presets().swap_remove(1).fitted(3840, 2160);
        assert_eq!((text.size, y), (112.0, 680.0));
    }
}
