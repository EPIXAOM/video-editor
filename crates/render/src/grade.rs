//! ค่าของ Color หนึ่งชุด แปลงเป็นตัวเลขที่ shader `fx_grade` ใช้โดยตรง
//!
//! ทุกเครื่องมือคิดต่อกันใน shader เดียวด้วยเลขทศนิยม ไม่ปัดเป็น 8 bit ระหว่างทาง

/// ค่าหลังแปลงเป็นสัดส่วนแล้ว ทุกค่าเริ่มต้นเป็น 0 ซึ่งไม่เปลี่ยนภาพ
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Grade {
    /// stop
    pub exposure: f32,
    /// -1 ถึง 1
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    pub temperature: f32,
    pub tint: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub whites: f32,
    pub blacks: f32,
    pub lift: Wheel,
    pub gamma: Wheel,
    pub gain: Wheel,
    pub offset: Wheel,
    /// ส่วนมืด กลาง สว่าง ตัวละ RGB
    pub balance: [[f32; 3]; 3],
    /// บวกคือมืดลง ลบคือสว่างขึ้น
    pub vignette: f32,
    pub vignette_size: f32,
    pub vignette_softness: f32,
    /// ตาราง 256 ช่อง: รวม แดง เขียว น้ำเงิน และตามสี: สี ความอิ่ม ความสว่าง
    pub curves: [Option<Vec<f32>>; 7],
}

/// ตำแหน่งบนวงล้อสี แดงอยู่ทางขวา (0°) เขียว 120° น้ำเงิน 240° ทวนเข็มนาฬิกา y ชี้ขึ้น
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Wheel {
    pub x: f32,
    pub y: f32,
    pub master: f32,
}

impl Wheel {
    /// ส่วนของสีรวมกันเป็นศูนย์ ค่ากลางของภาพจึงไม่สว่างขึ้นเมื่อเลื่อนสี
    fn rgb(self, color: f32, master: f32) -> [f32; 3] {
        let half = 3f32.sqrt() / 2.0;
        let (x, y) = (self.x, self.y);
        [x, -x / 2.0 + half * y, -x / 2.0 - half * y].map(|c| c * color + self.master * master)
    }
}

const VALUES: usize = 48;
const TABLE: usize = 256;
/// จำนวนตัวเลขต่อ Color หนึ่งชุดใน buffer
pub(crate) const STRIDE: usize = VALUES + 7 * TABLE;
/// ค่าที่เก็บในไฟล์เข้ารหัสด้วย gamma นี้เทียบกับแสงจริง (BT.1886)
const DISPLAY_GAMMA: f32 = 2.4;

impl Grade {
    /// ไม่เปลี่ยนภาพเลย จึงข้ามไปได้
    pub fn is_neutral(&self) -> bool {
        let same = Self {
            vignette_size: self.vignette_size,
            vignette_softness: self.vignette_softness,
            ..Self::default()
        };
        *self == same
    }

    pub(crate) fn write(&self, intensity: f32, out: &mut Vec<f32>) {
        let start = out.len();
        // การรับแสงและสมดุลแสงขาวคูณในแสงจริง ซึ่งเท่ากับคูณค่าที่เข้ารหัสด้วยค่ายกกำลัง 1/gamma
        let light = [
            2f32.powf(self.temperature * 0.8),
            2f32.powf(-self.tint * 0.6),
            2f32.powf(-self.temperature * 0.8),
        ];
        // ความสว่างของสีขาวคงเดิม
        let white = 0.2126 * light[0] + 0.7152 * light[1] + 0.0722 * light[2];
        let scale = light.map(|l| (l / white * 2f32.powf(self.exposure)).powf(1.0 / DISPLAY_GAMMA));
        out.extend(scale);
        out.extend([
            self.brightness * 0.5,
            4f32.powf(self.contrast),
            1.0 + self.saturation,
            // ขนาดเหล่านี้ทำให้เส้นความสว่างไม่ย้อนกลับแม้ปรับสุดทุกค่า
            self.highlights * 0.14,
            self.shadows * 0.14,
            self.whites * 0.2,
            self.blacks * 0.15,
        ]);
        out.extend(self.lift.rgb(0.2, 0.3));
        out.extend(self.gamma.rgb(0.7, 1.5).map(|g| 2f32.powf(-g)));
        out.extend(self.gain.rgb(0.6, 1.0).map(|g| 2f32.powf(g)));
        out.extend(self.offset.rgb(0.2, 0.5));
        out.extend(self.balance.iter().flatten().map(|v| v * 0.2));
        out.extend([
            self.vignette,
            self.vignette_size,
            self.vignette_softness.max(0.01),
        ]);
        out.extend(
            self.curves
                .iter()
                .map(|c| if c.is_some() { 1.0 } else { 0.0 }),
        );
        out.push(intensity.clamp(0.0, 1.0));
        out.resize(start + VALUES, 0.0);
        for (i, curve) in self.curves.iter().enumerate() {
            out.extend(curve.iter().flatten().copied().take(TABLE));
            out.resize(start + VALUES + (i + 1) * TABLE, 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_land_at_fixed_places() {
        let mut grade = Grade {
            vignette: 0.5,
            ..Grade::default()
        };
        grade.curves[2] = Some(vec![0.25; TABLE]);
        let mut out = vec![9.0; 3];
        grade.write(0.5, &mut out);
        let out = &out[3..];
        assert_eq!(out.len(), STRIDE);
        assert_eq!(&out[..3], &[1.0; 3]);
        assert_eq!(out[31], 0.5);
        assert_eq!(&out[34..41], &[0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(out[41], 0.5);
        let table = VALUES + 2 * TABLE;
        assert!(out[table..table + TABLE].iter().all(|&v| v == 0.25));
        assert_eq!((out[table - 1], out[table + TABLE]), (0.0, 0.0));
    }

    #[test]
    fn neutral_ignores_the_shape_of_an_unused_vignette() {
        let mut grade = Grade {
            vignette_size: 0.6,
            vignette_softness: 0.5,
            ..Grade::default()
        };
        assert!(grade.is_neutral());
        grade.gain.master = 0.01;
        assert!(!grade.is_neutral());
    }
}
