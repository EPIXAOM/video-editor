//! ลดเสียงรบกวนด้วย RNNoise (crate nnnoiseless) ซึ่งทำงานที่ 48 kHz ทีละ 10 ms
//! ความถี่สุ่มอื่นแปลงเป็น 48 kHz แล้วแปลงกลับ

use crate::Dsp;
use nnnoiseless::DenoiseState;
use std::collections::VecDeque;
use std::f64::consts::{PI, TAU};
use ve_core::audio::Filter;

const FRAME: usize = DenoiseState::FRAME_SIZE;
const RATE: u32 = 48_000;
/// ตัวลดเสียงรบกวนใช้หน่วยแบบ 16 bit
const UNIT: f32 = 32_768.0;

pub(crate) struct Denoise {
    amount: f32,
    /// จำนวน sample ใน 10 ms ที่ความถี่สุ่มจริง
    block: usize,
    channels: [Channel; 2],
    /// สองข้างเหมือนกันมาตลอด (เสียงพูดเกือบทั้งหมด) คิดข้างเดียวพอ
    same: bool,
    input: Vec<[f32; 2]>,
    output: VecDeque<[f32; 2]>,
    /// เสียงเดิมที่หน่วงให้ตรงกับเสียงที่ลดแล้ว
    dry: VecDeque<[f32; 2]>,
    latency: usize,
}

#[derive(Clone)]
struct Channel {
    state: Box<DenoiseState<'static>>,
    resample: Option<(Resampler, Resampler)>,
}

impl Channel {
    fn run(&mut self, samples: &mut [f32]) {
        let mut input = [0.0; FRAME];
        let mut output = [0.0; FRAME];
        match &mut self.resample {
            Some((up, _)) => up.process(samples, &mut input),
            None => input.copy_from_slice(samples),
        }
        input.iter_mut().for_each(|s| *s *= UNIT);
        self.state.process_frame(&mut output, &input);
        output.iter_mut().for_each(|s| *s /= UNIT);
        match &mut self.resample {
            Some((_, down)) => down.process(&output, samples),
            None => samples.copy_from_slice(&output),
        }
    }
}

/// อัตราที่ 10 ms ไม่เป็นจำนวนเต็มไม่มีในการ์ดเสียงทั่วไป ใช้ตัวลดเสียงตรง ๆ แทนการแปลง
fn converts(rate: u32) -> bool {
    rate != RATE && rate.is_multiple_of(100)
}

pub(crate) fn latency(rate: u32) -> usize {
    // หน่วงหนึ่งก้อนเพื่อรอให้ครบ 10 ms และอีกหนึ่งก้อนจากการซ้อนช่วงของ RNNoise
    if !converts(rate) {
        return FRAME * 2;
    }
    let block = rate as usize / 100;
    // หน่วงของขาแรกนับที่อัตราจริง ขาหลังนับที่ 48 kHz
    block * 2 + Resampler::delay(rate, RATE) + Resampler::delay(RATE, rate) * block / FRAME
}

impl Denoise {
    pub fn new(filter: &Filter, rate: u32) -> Self {
        let convert = converts(rate);
        let block = if convert { rate as usize / 100 } else { FRAME };
        let resample = convert.then(|| (Resampler::new(rate, RATE), Resampler::new(RATE, rate)));
        let channel = Channel {
            state: DenoiseState::new(),
            resample,
        };
        let latency = latency(rate);
        let mut new = Self {
            amount: 1.0,
            block,
            channels: [channel.clone(), channel],
            same: true,
            input: Vec::with_capacity(block),
            output: VecDeque::from(vec![[0.0; 2]; block]),
            dry: VecDeque::from(vec![[0.0; 2]; latency]),
            latency,
        };
        new.set(filter);
        new
    }

    fn run(&mut self) {
        if self.same && self.input.iter().any(|[l, r]| l != r) {
            self.same = false;
            self.channels[1] = self.channels[0].clone();
        }
        let mut sides = [0, 1].map(|c| self.input.iter().map(|f| f[c]).collect::<Vec<_>>());
        self.channels[0].run(&mut sides[0]);
        if self.same {
            sides[1] = sides[0].clone();
        } else {
            self.channels[1].run(&mut sides[1]);
        }
        let [left, right] = sides;
        self.output
            .extend(left.into_iter().zip(right).map(|(l, r)| [l, r]));
        self.input.clear();
    }
}

impl Dsp for Denoise {
    fn set(&mut self, f: &Filter) {
        self.amount = (f.value("amount") / 100.0) as f32;
    }

    fn process(&mut self, samples: &mut [f32]) {
        for frame in samples.as_chunks_mut::<2>().0 {
            self.input.push(*frame);
            self.dry.push_back(*frame);
            let clean = self.output.pop_front().unwrap_or_default();
            let dry = self.dry.pop_front().unwrap_or_default();
            for c in 0..2 {
                frame[c] = dry[c] + (clean[c] - dry[c]) * self.amount;
            }
            if self.input.len() == self.block {
                self.run();
            }
        }
    }

    fn latency(&self) -> usize {
        self.latency
    }
}

/// แปลงความถี่สุ่มทีละ 10 ms ด้วย windowed sinc แบบ polyphase ช่วงละจำนวนเต็มพอดีทั้งสองฝั่ง
#[derive(Clone)]
struct Resampler {
    up: usize,
    down: usize,
    taps: Vec<f32>,
    /// sample ก่อนหน้าที่ยังต้องใช้
    history: Vec<f32>,
}

impl Resampler {
    fn ratio(from: u32, to: u32) -> (usize, usize) {
        let divisor = gcd(from, to);
        ((to / divisor) as usize, (from / divisor) as usize)
    }

    /// จำนวน sample ฝั่งเข้าที่ผลช้ากว่า เป็นจำนวนเต็มของทั้งสองอัตรา เสียงเดิมกับเสียงที่ลดแล้วจึงตรงกันพอดี
    fn delay(from: u32, to: u32) -> usize {
        let (up, down) = Self::ratio(from, to);
        (40 * down.div_ceil(up)).next_multiple_of(down)
    }

    fn new(from: u32, to: u32) -> Self {
        let (up, down) = Self::ratio(from, to);
        let delay = Self::delay(from, to);
        let length = 2 * delay * up + 1;
        let middle = (length / 2) as f64;
        // เผื่อช่วงลาดก่อนถึงครึ่งของอัตราที่ต่ำกว่า
        let cutoff = 0.95 / up.max(down) as f64;
        let taps = (0..length).map(|i| {
            let x = i as f64 - middle;
            let sinc = if x == 0.0 {
                cutoff
            } else {
                (PI * cutoff * x).sin() / (PI * x)
            };
            let w = TAU * i as f64 / (length - 1) as f64;
            let window = 0.42 - 0.5 * w.cos() + 0.08 * (2.0 * w).cos();
            (sinc * window * up as f64) as f32
        });
        Self {
            up,
            down,
            taps: taps.collect(),
            history: vec![0.0; 2 * delay],
        }
    }

    fn process(&mut self, input: &[f32], output: &mut [f32]) {
        debug_assert_eq!(input.len() * self.up, output.len() * self.down);
        let kept = self.history.len();
        self.history.extend_from_slice(input);
        for (j, out) in output.iter_mut().enumerate() {
            let at = kept + j * self.down / self.up;
            let phase = j * self.down % self.up;
            let taps = self.taps[phase..].iter().step_by(self.up);
            let past = self.history[..=at].iter().rev();
            *out = taps.zip(past).map(|(t, s)| t * s).sum();
        }
        self.history.drain(..input.len());
    }
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ve_core::audio::FilterKind;

    /// แปลงไปและกลับแล้วต้องได้คลื่นเดิมที่ช้าลงตามที่บอก
    #[test]
    fn resampling_there_and_back_keeps_the_sound() {
        for rate in [44_100, 88_200, 96_000, 192_000, 32_000] {
            let block = rate as usize / 100;
            let (mut up, mut down) = (Resampler::new(rate, RATE), Resampler::new(RATE, rate));
            let back = Resampler::delay(RATE, rate);
            let delay = Resampler::delay(rate, RATE) + back * block / FRAME;
            assert_eq!(back * block % FRAME, 0, "{rate}");
            let wave = |i: i64| (TAU * 3000.0 * i as f64 / f64::from(rate)).sin();
            let mut worst = 0.0_f64;
            for b in 0..20 {
                let from = b * block as i64;
                let input: Vec<f32> = (from..).take(block).map(|i| wave(i) as f32).collect();
                let (mut middle, mut out) = ([0.0; FRAME], vec![0.0; block]);
                up.process(&input, &mut middle);
                down.process(&middle, &mut out);
                for (i, s) in (from..).zip(out).filter(|(i, _)| *i > 4 * delay as i64) {
                    worst = worst.max((f64::from(s) - wave(i - delay as i64)).abs());
                }
            }
            assert!(worst < 1e-3, "{rate}: {worst}");
        }
    }

    /// เทียบเสียงที่ลดแล้วกับเสียงเดิม ต้องตรงเวลากันตามค่าหน่วงที่แจ้ง
    #[test]
    fn the_reported_latency_is_the_real_one() {
        for rate in [48_000_u32, 44_100, 96_000] {
            let mut filter = Denoise::new(&Filter::new(FilterKind::NoiseSuppression), rate);
            let r = f64::from(rate);
            // เสียงคล้ายสระ: หลายฮาร์มอนิกที่ความถี่เปลี่ยนช้า ๆ ตัวลดเสียงจึงปล่อยผ่าน
            let voice = |i: usize| {
                let t = i as f64 / r;
                let phase = TAU * (140.0 * t + 6.0 * (TAU * 1.5 * t).sin() / TAU);
                let loud = 0.5 + 0.5 * (TAU * 3.0 * t).sin();
                let sum: f64 = (1..20)
                    .map(|k| (phase * f64::from(k)).sin() / f64::from(k))
                    .sum();
                (sum * loud * 0.2) as f32
            };
            let count = rate as usize * 3;
            let input: Vec<f32> = (0..count).map(voice).collect();
            let mut out: Vec<f32> = input.iter().flat_map(|s| [*s, *s]).collect();
            filter.process(&mut out);
            let latency = filter.latency();
            let score = |shift: usize| {
                let pairs = (count / 2..count).map(|i| out[i * 2] * input[i - shift]);
                pairs.map(f64::from).sum::<f64>()
            };
            let range = latency - 60..=latency + 60;
            let best = range.max_by(|a, b| score(*a).total_cmp(&score(*b)));
            let best = best.unwrap_or_default();
            assert!(
                best.abs_diff(latency) <= rate.div_ceil(RATE) as usize,
                "{rate}: {best} instead of {latency}"
            );
        }
    }
}
