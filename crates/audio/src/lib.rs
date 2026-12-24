//! ตัวประมวลผลเสียงและตัวผสม ใช้ชุดเดียวกันทั้ง Preview และ Export
//!
//! เสียงเป็น f32 แบบ stereo สลับซ้ายขวา ทุกตัวคิดทีละ sample ผลจึงไม่ขึ้นกับขนาดก้อนที่ส่งเข้ามา

mod biquad;
mod denoise;
mod dynamics;
mod mixer;
mod space;

pub use mixer::{Levels, Mixer, Plan, same_sources, same_timing};

use ve_core::audio::{Filter, FilterKind};

pub const CHANNELS: usize = 2;

/// Filter หนึ่งตัวพร้อมสถานะ
pub trait Dsp: Send {
    /// เปลี่ยนค่าโดยไม่ล้างสถานะ ปรับระหว่างเล่นจึงไม่สะดุด
    fn set(&mut self, filter: &Filter);
    fn process(&mut self, samples: &mut [f32]);
    /// จำนวน sample ที่เสียงออกช้ากว่าเสียงเข้า
    fn latency(&self) -> usize {
        0
    }
}

/// สร้างตัวประมวลผลที่ความถี่สุ่ม `rate`
pub fn build(filter: &Filter, rate: u32) -> Box<dyn Dsp> {
    let r = f64::from(rate);
    match filter.kind {
        FilterKind::NoiseGate => Box::new(dynamics::Gate::new(filter, r)),
        FilterKind::NoiseSuppression => Box::new(denoise::Denoise::new(filter, rate)),
        FilterKind::Expander => Box::new(dynamics::Expander::new(filter, r)),
        FilterKind::Compressor => Box::new(dynamics::Compressor::new(filter, r)),
        FilterKind::Limiter => Box::new(dynamics::Limiter::new(filter, r)),
        FilterKind::Equalizer | FilterKind::HighPass | FilterKind::LowPass => {
            Box::new(biquad::Bands::new(filter, r))
        }
        FilterKind::Gain => Box::new(mixer::Gain::new(filter, r)),
        FilterKind::DeEsser => Box::new(dynamics::DeEsser::new(filter, r)),
        FilterKind::Reverb => Box::new(space::Reverb::new(filter, r)),
        FilterKind::Delay => Box::new(space::Delay::new(filter, r)),
    }
}

/// ผลของ Filter ความถี่เป็น dB ที่แต่ละความถี่ Filter ชนิดอื่นได้ 0
pub fn response(filter: &Filter, rate: u32, frequencies: &[f64]) -> Vec<f64> {
    let bands = match filter.kind {
        FilterKind::Equalizer | FilterKind::HighPass | FilterKind::LowPass => {
            Some(biquad::Bands::new(filter, f64::from(rate)))
        }
        _ => None,
    };
    let at = |f: &f64| bands.as_ref().map_or(0.0, |b| b.response(*f));
    frequencies.iter().map(at).collect()
}

/// ค่าหน่วงของ Filter โดยไม่ต้องสร้างตัวประมวลผล
pub(crate) fn latency(filter: &Filter, rate: u32) -> usize {
    match filter.kind {
        FilterKind::Limiter => dynamics::look_ahead(f64::from(rate)),
        FilterKind::NoiseSuppression => denoise::latency(rate),
        _ => 0,
    }
}

/// เวลาโดยประมาณที่เสียงก่อนหน้ายังมีผลต่อเสียงปัจจุบัน เป็นวินาที
/// เริ่มเล่นกลางเรื่องจึงประมวลผลล่วงหน้านานเท่านี้ เพื่อให้ได้เสียงเหมือนเล่นมาจากต้น
pub(crate) fn memory(filter: &Filter) -> f64 {
    let ms = |key| filter.value(key) / 1000.0;
    let seconds = match filter.kind {
        FilterKind::Gain => 0.0,
        FilterKind::Equalizer | FilterKind::HighPass | FilterKind::LowPass => 0.25,
        FilterKind::DeEsser => 0.5,
        FilterKind::NoiseGate => ms("hold") + 8.0 * ms("release"),
        FilterKind::Expander | FilterKind::Compressor | FilterKind::Limiter => 8.0 * ms("release"),
        FilterKind::NoiseSuppression => 3.0,
        FilterKind::Reverb => 3.0,
        FilterKind::Delay => {
            let feedback = (filter.value("feedback") / 100.0).max(0.001);
            // จนเสียงสะท้อนเบาลง 60 dB
            ms("time") * (1.0 + 0.001_f64.ln() / feedback.ln())
        }
    };
    seconds.min(4.0)
}

pub(crate) fn gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

pub(crate) fn decibels(level: f64) -> f64 {
    20.0 * level.max(1e-9).log10()
}

/// สัมประสิทธิ์ของการไล่ค่าแบบ exponential ที่ไปถึง 63% ใน `ms`
pub(crate) fn follow(ms: f64, rate: f64) -> f64 {
    1.0 - (-1000.0 / (ms.max(0.01) * rate)).exp()
}

/// เลขที่เล็กมากทำให้ CPU ช้าลงหลายสิบเท่า และไม่มีใครได้ยิน
pub(crate) fn tiny_to_zero(v: f64) -> f64 {
    if v.abs() < 1e-30 { 0.0 } else { v }
}
