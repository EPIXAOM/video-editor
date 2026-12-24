//! Filter ความถี่ สูตรจาก Audio EQ Cookbook ของ Robert Bristow-Johnson

use crate::{Dsp, decibels, tiny_to_zero};
use std::f64::consts::TAU;
use ve_core::audio::{Filter, FilterKind};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Shape {
    HighPass,
    LowPass,
    LowShelf(f64),
    Peak(f64),
    HighShelf(f64),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    /// สถานะของซ้ายและขวา
    z: [[f64; 2]; 2],
}

impl Biquad {
    /// เปลี่ยนค่าโดยเก็บสถานะไว้
    pub fn tune(&mut self, shape: Shape, frequency: f64, q: f64, rate: f64) {
        let w = TAU * frequency.min(rate * 0.49) / rate;
        let (sin, cos) = w.sin_cos();
        let alpha = sin / (2.0 * q);
        let (b, a) = match shape {
            Shape::HighPass => {
                let k = (1.0 + cos) / 2.0;
                ([k, -2.0 * k, k], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
            }
            Shape::LowPass => {
                let k = (1.0 - cos) / 2.0;
                ([k, 2.0 * k, k], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
            }
            Shape::Peak(db) => {
                let g = 10f64.powf(db / 40.0);
                (
                    [1.0 + alpha * g, -2.0 * cos, 1.0 - alpha * g],
                    [1.0 + alpha / g, -2.0 * cos, 1.0 - alpha / g],
                )
            }
            Shape::LowShelf(db) | Shape::HighShelf(db) => {
                let g = 10f64.powf(db / 40.0);
                // ฝั่งแหลมคือฝั่งทุ้มที่กลับเครื่องหมายของ cos
                let (s, c) = if matches!(shape, Shape::LowShelf(_)) {
                    (1.0, cos)
                } else {
                    (-1.0, -cos)
                };
                let k = 2.0 * g.sqrt() * alpha;
                (
                    [
                        g * ((g + 1.0) - (g - 1.0) * c + k),
                        s * 2.0 * g * ((g - 1.0) - (g + 1.0) * c),
                        g * ((g + 1.0) - (g - 1.0) * c - k),
                    ],
                    [
                        (g + 1.0) + (g - 1.0) * c + k,
                        s * -2.0 * ((g - 1.0) + (g + 1.0) * c),
                        (g + 1.0) + (g - 1.0) * c - k,
                    ],
                )
            }
        };
        self.b = b.map(|v| v / a[0]);
        self.a = [a[1] / a[0], a[2] / a[0]];
    }

    /// ขนาดของผลที่ `frequency` เป็น dB
    fn response(&self, frequency: f64, rate: f64) -> f64 {
        let (sin, cos) = (TAU * frequency / rate).sin_cos();
        let (sin2, cos2) = (2.0 * sin * cos, 2.0 * cos * cos - 1.0);
        let size = |c: [f64; 3]| (c[0] + c[1] * cos + c[2] * cos2).hypot(c[1] * sin + c[2] * sin2);
        decibels(size(self.b) / size([1.0, self.a[0], self.a[1]]))
    }

    #[inline]
    pub fn tick(&mut self, channel: usize, x: f64) -> f64 {
        let z = &mut self.z[channel];
        let y = self.b[0] * x + z[0];
        z[0] = tiny_to_zero(self.b[1] * x - self.a[0] * y + z[1]);
        z[1] = tiny_to_zero(self.b[2] * x - self.a[1] * y);
        y
    }
}

/// Equalizer, High Pass และ Low Pass คือ Biquad หลายตัวต่อกัน
pub(crate) struct Bands {
    rate: f64,
    bands: Vec<Biquad>,
}

fn shapes(filter: &Filter) -> Vec<(Shape, f64, f64)> {
    let v = |key| filter.value(key);
    if filter.kind == FilterKind::Equalizer {
        return vec![
            (Shape::LowShelf(v("lowGain")), v("lowFrequency"), v("lowQ")),
            (Shape::Peak(v("midGain")), v("midFrequency"), v("midQ")),
            (
                Shape::HighShelf(v("highGain")),
                v("highFrequency"),
                v("highQ"),
            ),
        ];
    }
    let shape = if filter.kind == FilterKind::HighPass {
        Shape::HighPass
    } else {
        Shape::LowPass
    };
    // Butterworth: ที่ความถี่ตัดเบาลง 3 dB พอดีทั้งสองแบบ
    let q: &[f64] = if filter.choice("slope") == 0 {
        &[std::f64::consts::FRAC_1_SQRT_2]
    } else {
        &[0.541_196_100_146_197, 1.306_562_964_876_377]
    };
    q.iter().map(|q| (shape, v("frequency"), *q)).collect()
}

impl Bands {
    pub fn new(filter: &Filter, rate: f64) -> Self {
        let mut new = Self {
            rate,
            bands: Vec::new(),
        };
        new.set(filter);
        new
    }

    pub fn response(&self, frequency: f64) -> f64 {
        let bands = self.bands.iter();
        bands.map(|b| b.response(frequency, self.rate)).sum()
    }
}

impl Dsp for Bands {
    fn set(&mut self, filter: &Filter) {
        let shapes = shapes(filter);
        self.bands.resize_with(shapes.len(), Biquad::default);
        for (band, (shape, frequency, q)) in self.bands.iter_mut().zip(shapes) {
            band.tune(shape, frequency, q, self.rate);
        }
    }

    fn process(&mut self, samples: &mut [f32]) {
        for band in &mut self.bands {
            for frame in samples.as_chunks_mut::<2>().0 {
                for (channel, sample) in frame.iter_mut().enumerate() {
                    *sample = band.tick(channel, f64::from(*sample)) as f32;
                }
            }
        }
    }
}
