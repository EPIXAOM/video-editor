//! เสียงก้องและเสียงสะท้อน

use crate::{Dsp, follow, tiny_to_zero};
use ve_core::audio::Filter;

/// ความดังของเสียงเดิมและเสียงที่เพิ่ม ที่ 50% ดังเต็มทั้งคู่
fn blend(percent: f64) -> (f64, f64) {
    let wet = percent / 100.0;
    ((2.0 - 2.0 * wet).min(1.0), (2.0 * wet).min(1.0))
}

struct Line {
    buffer: Vec<f64>,
    at: usize,
}

impl Line {
    fn new(length: usize) -> Self {
        Self {
            buffer: vec![0.0; length.max(1)],
            at: 0,
        }
    }

    /// ค่าที่เก่าที่สุด ซึ่งจะถูกแทนด้วย `write` ครั้งถัดไป
    fn oldest(&self) -> f64 {
        self.buffer[self.at]
    }

    fn write(&mut self, value: f64) {
        self.buffer[self.at] = tiny_to_zero(value);
        self.at = (self.at + 1) % self.buffer.len();
    }

    /// ค่าเมื่อ `delay` sample ก่อน (มีทศนิยมได้) เรียกก่อน `write`
    fn read(&self, delay: f64) -> f64 {
        let length = self.buffer.len();
        let whole = delay as usize;
        let part = delay - whole as f64;
        let get = |d: usize| self.buffer[(self.at + length - d.min(length)) % length];
        if part == 0.0 {
            return get(whole);
        }
        get(whole) * (1.0 - part) + get(whole + 1) * part
    }
}

/// ความยาวจาก Freeverb (Jezar, สาธารณสมบัติ) ที่ 44.1 kHz ย่อขยายตามความถี่สุ่ม
const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASSES: [usize; 4] = [556, 441, 341, 225];
/// ข้างขวายาวกว่าเล็กน้อย เสียงก้องจึงกว้าง
const SPREAD: usize = 23;
const MAX_PRE_DELAY: f64 = 0.2;

struct Side {
    combs: Vec<(Line, f64)>,
    allpasses: Vec<Line>,
}

impl Side {
    fn new(rate: f64, spread: usize) -> Self {
        let line = |n: &usize| Line::new(((n + spread) as f64 * rate / 44_100.0).round() as usize);
        Self {
            combs: COMBS.iter().map(|n| (line(n), 0.0)).collect(),
            allpasses: ALLPASSES.iter().map(line).collect(),
        }
    }

    fn tick(&mut self, input: f64, feedback: f64, damping: f64) -> f64 {
        let mut out = 0.0;
        for (line, low) in &mut self.combs {
            let y = line.oldest();
            *low = tiny_to_zero(y * (1.0 - damping) + *low * damping);
            line.write(input + *low * feedback);
            out += y;
        }
        for line in &mut self.allpasses {
            let delayed = line.oldest();
            line.write(out + delayed * 0.5);
            out = delayed - out;
        }
        out
    }
}

pub(crate) struct Reverb {
    rate: f64,
    sides: [Side; 2],
    before: Line,
    pre_delay: f64,
    feedback: f64,
    damping: f64,
    dry: f64,
    wet: f64,
}

impl Reverb {
    pub fn new(filter: &Filter, rate: f64) -> Self {
        let mut new = Self {
            rate,
            sides: [Side::new(rate, 0), Side::new(rate, SPREAD)],
            before: Line::new((MAX_PRE_DELAY * rate) as usize + 2),
            pre_delay: 0.0,
            feedback: 0.0,
            damping: 0.0,
            dry: 1.0,
            wet: 0.0,
        };
        new.set(filter);
        new
    }
}

impl Dsp for Reverb {
    fn set(&mut self, f: &Filter) {
        self.feedback = 0.7 + 0.25 * f.value("size") / 100.0;
        self.damping = 0.6 * f.value("damping") / 100.0;
        self.pre_delay = (f.value("preDelay") / 1000.0 * self.rate).round();
        (self.dry, self.wet) = blend(f.value("mix"));
    }

    fn process(&mut self, samples: &mut [f32]) {
        /// ให้เสียงก้องดังใกล้เคียงกับเสียงเดิมเมื่อผสมเต็มที่
        const LEVEL: f64 = 0.045;
        for frame in samples.as_chunks_mut::<2>().0 {
            let input = (f64::from(frame[0]) + f64::from(frame[1])) * LEVEL;
            let delayed = if self.pre_delay == 0.0 {
                input
            } else {
                self.before.read(self.pre_delay)
            };
            self.before.write(input);
            for (sample, side) in frame.iter_mut().zip(&mut self.sides) {
                let wet = side.tick(delayed, self.feedback, self.damping);
                *sample = (f64::from(*sample) * self.dry + wet * self.wet) as f32;
            }
        }
    }
}

pub(crate) struct Delay {
    rate: f64,
    lines: [Line; 2],
    /// ระยะที่ใช้อยู่ ไล่ตาม `target` เมื่อปรับระหว่างเล่น จึงไม่มีเสียงกระตุก
    now: f64,
    target: f64,
    glide: f64,
    feedback: f64,
    crossed: bool,
    dry: f64,
    wet: f64,
}

impl Delay {
    pub fn new(filter: &Filter, rate: f64) -> Self {
        let line = || Line::new((2.0 * rate) as usize + 2);
        let mut new = Self {
            rate,
            lines: [line(), line()],
            now: 0.0,
            target: 0.0,
            glide: follow(60.0, rate),
            feedback: 0.0,
            crossed: false,
            dry: 1.0,
            wet: 0.0,
        };
        new.set(filter);
        new.now = new.target;
        new
    }
}

impl Dsp for Delay {
    fn set(&mut self, f: &Filter) {
        self.target = (f.value("time") / 1000.0 * self.rate).round().max(1.0);
        self.feedback = f.value("feedback") / 100.0;
        self.crossed = f.choice("mode") == 1;
        (self.dry, self.wet) = blend(f.value("mix"));
    }

    fn process(&mut self, samples: &mut [f32]) {
        for frame in samples.as_chunks_mut::<2>().0 {
            if self.now != self.target {
                self.now += (self.target - self.now) * self.glide;
                if (self.now - self.target).abs() < 0.01 {
                    self.now = self.target;
                }
            }
            let input = frame.map(f64::from);
            let echo = [0, 1].map(|c| self.lines[c].read(self.now));
            let written = if self.crossed {
                // เข้าข้างซ้ายก่อนแล้วสลับไปขวา
                let mono = (input[0] + input[1]) / 2.0;
                [mono + echo[1] * self.feedback, echo[0]]
            } else {
                [0, 1].map(|c| input[c] + echo[c] * self.feedback)
            };
            for c in 0..2 {
                self.lines[c].write(written[c]);
                frame[c] = (input[c] * self.dry + echo[c] * self.wet) as f32;
            }
        }
    }
}
