//! ซ้อนภาพหลายชั้นเป็นภาพเดียว ใช้ร่วมกันทั้ง Preview และ Export
//!
//! ภาพเข้าและออกเป็น YUV420 (BT.709 ช่วงจำกัด) แบบเดียวกับที่ FFmpeg ถอดรหัสและเข้ารหัส
//! ชั้นที่ไม่ย่อขยาย ไม่หมุน ไม่ตัดขอบ และวางที่ตำแหน่งเต็มพิกเซลคู่ ผสมด้วย CPU
//! ชั้นทึบจึงได้ภาพเดิมทุก byte เหมือน v0.1
//! นอกนั้นใช้การ์ดจอผ่าน wgpu ถ้าไม่มีการ์ดจอที่ใช้ได้ Windows มี WARP ซึ่งช้าแต่ทำงานได้

mod gpu;
mod grade;

pub use gpu::{GpuInfo, gpu_info};
pub use grade::{Grade, Wheel};
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("no graphics adapter: {0}")]
    NoAdapter(String),
    #[error("graphics device failed: {0}")]
    Device(String),
    #[error("layer {index} is {got} bytes, expected {expected}")]
    BadLayer {
        index: usize,
        got: usize,
        expected: usize,
    },
}

pub type Result<T> = std::result::Result<T, RenderError>;

/// ตำแหน่งของชั้นบนภาพผลลัพธ์ หน่วยเป็นพิกเซลของภาพผลลัพธ์
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// จุดกึ่งกลางของชั้น
    pub center_x: f32,
    pub center_y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    /// องศา ตามเข็มนาฬิกา
    pub rotation: f32,
    /// ตัดขอบออกเป็นสัดส่วนของภาพ ซ้าย บน ขวา ล่าง
    pub crop: [f32; 4],
}

impl Placement {
    /// กึ่งกลางภาพผลลัพธ์ ขนาดเดิม
    pub fn centered(width: u32, height: u32) -> Self {
        Self {
            center_x: width as f32 / 2.0,
            center_y: height as f32 / 2.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation: 0.0,
            crop: [0.0; 4],
        }
    }
}

/// Effect หนึ่งตัว ค่าที่เป็นพิกเซลเป็นพิกเซลของชั้นนี้แล้ว (ย่อตาม Preview แล้ว)
#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    Blur {
        radius: f32,
        horizontal: bool,
        vertical: bool,
    },
    /// `amount` 1 คือ 100%
    Sharpen {
        amount: f32,
        radius: f32,
    },
    /// `strength` 1 คือ 100%, `threshold` 0 ถึง 1
    Glow {
        strength: f32,
        threshold: f32,
        radius: f32,
    },
    /// เงาสีดำเลื่อนไป (`dx`, `dy`) `opacity` 0 ถึง 1
    Shadow {
        opacity: f32,
        dx: f32,
        dy: f32,
        softness: f32,
    },
    /// `phase` เป็นเรเดียน
    Wave {
        amplitude: f32,
        wavelength: f32,
        phase: f32,
        vertical: bool,
    },
    /// `amount` 0 ถึง 1
    Noise {
        amount: f32,
        color: bool,
    },
    Grain {
        amount: f32,
        size: f32,
    },
    /// ทุกค่า 0 ถึง 1
    Vignette {
        amount: f32,
        size: f32,
        softness: f32,
    },
    /// ทุกค่า -1 ถึง 1 0 คือไม่เปลี่ยน
    BasicColor {
        brightness: f32,
        contrast: f32,
        saturation: f32,
    },
    Grade(Arc<Grade>),
    Pixelate {
        size: f32,
    },
    Posterize {
        levels: f32,
    },
    Flip {
        horizontal: bool,
        vertical: bool,
    },
    /// `position` 0 ถึง 1 ของชั้น `side` 0 ซ้ายไปขวา 1 ขวาไปซ้าย 2 บนลงล่าง 3 ล่างขึ้นบน
    Mirror {
        position: f32,
        side: u32,
    },
}

impl Effect {
    /// ระยะที่ภาพอาจล้นออกนอกชั้น (พิกเซล) เช่นเงาและแสงที่ฟุ้ง
    fn reach(&self) -> f32 {
        let spread = |radius: f32| 1.5 * radius.max(0.0);
        match *self {
            Self::Blur { radius, .. } => spread(radius),
            Self::Glow { radius, .. } => spread(radius),
            Self::Shadow {
                dx, dy, softness, ..
            } => dx.hypot(dy) + spread(softness),
            Self::Wave { amplitude, .. } => amplitude.abs(),
            _ => 0.0,
        }
    }
}

/// Effect พร้อมความแรง 0 ถึง 1 ซึ่งเป็นสัดส่วนผสมกับภาพก่อนเข้า Effect
#[derive(Debug, Clone, PartialEq)]
pub struct EffectPass {
    pub effect: Effect,
    pub intensity: f32,
}

/// ภาพหนึ่งชั้น `yuv` คือ Y ตามด้วย U และ V ขนาด `width`×`height` ซึ่งเป็นเลขคู่
pub struct Layer<'a> {
    pub yuv: &'a [u8],
    /// ความทึบรายพิกเซลขนาดเท่า Y ไม่มีคือทึบทั้งภาพ
    pub alpha: Option<&'a [u8]>,
    pub width: u32,
    pub height: u32,
    pub placement: Placement,
    /// 0 คือโปร่งใสทั้งหมด 1 คือทึบ
    pub opacity: f32,
    /// ทำตามลำดับ ตัวที่ความแรงเป็น 0 ถูกข้ามไป ภาพจึงเท่ากับไม่มี Effect ตัวนั้น
    pub effects: Vec<EffectPass>,
    /// ค่าตั้งต้นของตัวเลขสุ่ม เช่นหมายเลขเฟรม สัญญาณรบกวนจึงเปลี่ยนทุกเฟรมแต่ได้ภาพเดิมทุกครั้ง
    pub seed: u32,
}

impl Layer<'_> {
    fn check(&self, index: usize) -> Result<()> {
        let bad = |got: usize, expected: usize| RenderError::BadLayer {
            index,
            got,
            expected,
        };
        let expected = yuv420_len(self.width, self.height);
        if self.yuv.len() != expected {
            return Err(bad(self.yuv.len(), expected));
        }
        let luma = self.width as usize * self.height as usize;
        match self.alpha {
            Some(alpha) if alpha.len() != luma => Err(bad(alpha.len(), luma)),
            _ => Ok(()),
        }
    }

    /// Effect ที่มีผลต่อภาพ
    fn active_effects(&self) -> impl Iterator<Item = &EffectPass> {
        self.effects.iter().filter(|e| {
            let neutral = matches!(&e.effect, Effect::Grade(g) if g.is_neutral());
            e.intensity > 0.0 && !neutral
        })
    }

    /// ขอบโปร่งใสรอบชั้นที่ Effect ต้องใช้ เป็นเลขคู่ และไม่เกินครึ่งของด้านที่ยาวกว่า
    fn margin(&self) -> u32 {
        let reach: f32 = self.active_effects().map(|e| e.effect.reach()).sum();
        let limit = self.width.max(self.height) / 2;
        ((reach.ceil() as u32).div_ceil(2) * 2).min(limit / 2 * 2)
    }

    /// ตำแหน่งมุมซ้ายบนถ้าผสมด้วย CPU ได้
    fn plain_offset(&self) -> Option<(i64, i64)> {
        if self.active_effects().next().is_some() {
            return None;
        }
        let p = &self.placement;
        let still = p.scale_x == 1.0
            && p.scale_y == 1.0
            && p.rotation.rem_euclid(360.0) == 0.0
            && p.crop == [0.0; 4];
        let left = p.center_x - self.width as f32 / 2.0;
        let top = p.center_y - self.height as f32 / 2.0;
        // ตำแหน่งคู่จึงวาง U และ V ได้ตรงพิกเซลด้วย
        let even = |v: f32| v.fract() == 0.0 && (v as i64) % 2 == 0;
        (still && even(left) && even(top)).then_some((left as i64, top as i64))
    }
}

/// วิธีเปลี่ยนจากภาพหนึ่งเป็นอีกภาพ ค่าเป็นพิกเซลของภาพผลลัพธ์
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Mix {
    /// จางเข้าหากัน ฝั่งที่ไม่มีภาพคือโปร่งใส จึงใช้เป็น Fade ได้
    Dissolve,
    /// ผ่านสีเต็มจอ (RGB 0 ถึง 1)
    Dip {
        color: [f32; 3],
    },
    /// `direction` 0 ซ้ายไปขวา 1 ขวาไปซ้าย 2 บนลงล่าง 3 ล่างขึ้นบน
    Wipe {
        direction: u32,
        softness: f32,
    },
    Slide {
        direction: u32,
    },
    /// `amount` 0.6 คือขยาย 60%
    Zoom {
        amount: f32,
    },
    /// เบลอมากสุดตรงกลาง
    Blur {
        radius: f32,
    },
}

/// Transition ระหว่างสองชั้น อ้างด้วยลำดับใน `layers` ทั้งสองชั้นถูกรวมเป็นภาพเดียวก่อนซ้อนลงไป
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transition {
    pub from: Option<usize>,
    pub to: Option<usize>,
    pub mix: Mix,
    /// 0 คือเห็นแต่ `from` 1 คือเห็นแต่ `to`
    pub progress: f32,
}

impl Transition {
    fn has(&self, layer: usize) -> bool {
        self.from == Some(layer) || self.to == Some(layer)
    }

    /// ชั้นบนสุดของคู่นี้ รวมภาพเมื่อวาดชั้นนี้เสร็จ
    fn last(&self) -> Option<usize> {
        self.from.max(self.to)
    }
}

pub fn yuv420_len(width: u32, height: u32) -> usize {
    let (w, h) = (width as usize, height as usize);
    w * h + 2 * (w / 2) * (h / 2)
}

/// ใช้ซ้ำได้ทุกเฟรม เก็บ texture ของการ์ดจอไว้ ไม่สร้างใหม่ทุกครั้ง
#[derive(Default)]
pub struct Compositor {
    gpu: Option<gpu::Frame>,
    /// ใช้การ์ดจอแม้ผสมด้วย CPU ได้ สำหรับ test ที่เทียบสองเส้นทาง
    force_gpu: bool,
    /// ครั้งสุดท้ายที่ใช้การ์ดจอ สำหรับ test และสถิติ
    used_gpu: bool,
}

impl Compositor {
    pub fn new() -> Self {
        Self::default()
    }

    #[doc(hidden)]
    pub fn force_gpu(mut self) -> Self {
        self.force_gpu = true;
        self
    }

    pub fn used_gpu(&self) -> bool {
        self.used_gpu
    }

    /// วาด `layers` จากล่างขึ้นบนบนพื้นดำ ต่อท้าย `out` เป็นภาพขนาด `width`×`height`
    ///
    /// ถ้าการ์ดจอใช้ไม่ได้ จะยังได้ภาพโดยวางทุกชั้นตรงกลางขนาดเดิม พร้อมคืนสาเหตุ
    pub fn compose(
        &mut self,
        width: u32,
        height: u32,
        layers: &[Layer<'_>],
        out: &mut Vec<u8>,
    ) -> Result<()> {
        self.compose_with(width, height, layers, &[], out)
    }

    /// เหมือน `compose` แต่บางชั้นเป็นคู่ของ Transition ซึ่งใช้การ์ดจอเสมอ
    pub fn compose_with(
        &mut self,
        width: u32,
        height: u32,
        layers: &[Layer<'_>],
        transitions: &[Transition],
        out: &mut Vec<u8>,
    ) -> Result<()> {
        for (index, layer) in layers.iter().enumerate() {
            layer.check(index)?;
        }
        // ชั้นที่มองไม่เห็นข้ามไปเลย
        let visible: Vec<&Layer<'_>> = layers
            .iter()
            // ลำดับชั้นต้องคงเดิมเมื่อ Transition อ้างถึง
            .filter(|l| l.opacity > 0.0 || !transitions.is_empty())
            .collect();
        let plain: Option<Vec<(i64, i64)>> = visible.iter().map(|l| l.plain_offset()).collect();
        let plain = plain.filter(|_| transitions.is_empty());
        self.used_gpu = false;
        if let Some(offsets) = plain.filter(|_| !self.force_gpu) {
            cpu_compose(width, height, &visible, &offsets, out);
            return Ok(());
        }
        let start = out.len();
        let frame = match &mut self.gpu {
            Some(frame) if frame.fits(width, height) => Ok(frame),
            slot => gpu::Frame::new(width, height).map(|f| slot.insert(f)),
        };
        let result = frame.and_then(|frame| {
            self.used_gpu = true;
            frame.compose(&visible, transitions, out)
        });
        if result.is_err() {
            out.truncate(start);
            let offsets: Vec<(i64, i64)> = visible
                .iter()
                .map(|l| {
                    (
                        i64::from(width.saturating_sub(l.width) / 4 * 2),
                        i64::from(height.saturating_sub(l.height) / 4 * 2),
                    )
                })
                .collect();
            cpu_compose(width, height, &visible, &offsets, out);
        }
        result
    }
}

fn cpu_compose(
    width: u32,
    height: u32,
    layers: &[&Layer<'_>],
    offsets: &[(i64, i64)],
    out: &mut Vec<u8>,
) {
    let start = out.len();
    out.resize(start + yuv420_len(width, height), 0);
    let frame = &mut out[start..];
    let luma = width as usize * height as usize;
    frame[..luma].fill(16);
    frame[luma..].fill(128);
    for (layer, &(left, top)) in layers.iter().zip(offsets) {
        blend(frame, width, height, layer, left, top);
    }
}

/// ผสมส่วนที่อยู่ในภาพ ส่วนที่เลยขอบถูกตัดทิ้ง
///
/// ผสมในค่า YUV โดยตรง ซึ่งให้ผลเท่ากับผสมใน RGB เพราะการแปลงสีเป็นเชิงเส้น
fn blend(frame: &mut [u8], width: u32, height: u32, layer: &Layer<'_>, left: i64, top: i64) {
    let (fw, fh) = (i64::from(width), i64::from(height));
    let (lw, lh) = (i64::from(layer.width), i64::from(layer.height));
    let opacity = (layer.opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    let planes = [
        (0_usize, 0_usize, 1_i64),
        ((fw * fh) as usize, (lw * lh) as usize, 2),
        (
            (fw * fh + (fw / 2) * (fh / 2)) as usize,
            (lw * lh + (lw / 2) * (lh / 2)) as usize,
            2,
        ),
    ];
    for (out_at, in_at, step) in planes {
        let (pw, ph, sw, sh) = (fw / step, fh / step, lw / step, lh / step);
        let (x, y) = (left / step, top / step);
        let x0 = x.max(0);
        let x1 = (x + sw).min(pw);
        if x0 >= x1 {
            continue;
        }
        for row in y.max(0)..(y + sh).min(ph) {
            let (sx, sy) = ((x0 - x) as usize, (row - y) as usize);
            let source = in_at + sy * sw as usize + sx;
            let target = out_at + (row * pw + x0) as usize;
            let len = (x1 - x0) as usize;
            let dst = &mut frame[target..target + len];
            let src = &layer.yuv[source..source + len];
            if layer.alpha.is_none() && opacity == 255 {
                dst.copy_from_slice(src);
                continue;
            }
            for (i, (d, &s)) in dst.iter_mut().zip(src).enumerate() {
                let a = match layer.alpha {
                    None => 255,
                    Some(alpha) if step == 1 => u32::from(alpha[sy * lw as usize + sx + i]),
                    // ความทึบของจุดสีคือค่าเฉลี่ยของ 2x2 พิกเซล
                    Some(alpha) => {
                        let at = (2 * sy) * lw as usize + 2 * (sx + i);
                        let w = lw as usize;
                        (u32::from(alpha[at])
                            + u32::from(alpha[at + 1])
                            + u32::from(alpha[at + w])
                            + u32::from(alpha[at + w + 1])
                            + 2)
                            / 4
                    }
                };
                let a = a * opacity;
                if a == 255 * 255 {
                    *d = s;
                } else if a > 0 {
                    let mixed = u32::from(*d) * (255 * 255 - a) + u32::from(s) * a;
                    *d = ((mixed + 255 * 255 / 2) / (255 * 255)) as u8;
                }
            }
        }
    }
}
