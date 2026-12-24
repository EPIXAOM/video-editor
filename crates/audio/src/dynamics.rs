//! Filter ที่ปรับความดังตามความดังของเสียงเอง สองข้างใช้ค่าเดียวกันเสมอ เสียงจึงไม่เอียงไปข้างหนึ่ง

use crate::biquad::{Biquad, Shape};
use crate::{Dsp, decibels, follow, gain};
use std::collections::VecDeque;
use ve_core::audio::Filter;

/// ค่าสูงสุดของ `window` sample ล่าสุด
struct WindowMax {
    window: u64,
    now: u64,
    /// ค่าที่ยังมีโอกาสเป็นค่าสูงสุด เรียงจากมากไปน้อย
    queue: VecDeque<(u64, f64)>,
}

impl WindowMax {
    fn new(window: usize) -> Self {
        Self {
            window: window.max(1) as u64,
            now: 0,
            queue: VecDeque::with_capacity(window + 1),
        }
    }

    fn push(&mut self, value: f64) -> f64 {
        self.now += 1;
        while self.queue.back().is_some_and(|(_, v)| *v <= value) {
            self.queue.pop_back();
        }
        self.queue.push_back((self.now, value));
        while self
            .queue
            .front()
            .is_some_and(|(at, _)| at + self.window <= self.now)
        {
            self.queue.pop_front();
        }
        self.queue.front().map_or(value, |(_, v)| *v)
    }
}

/// ระดับเสียงเป็น dB จากยอดคลื่นใน 10 ms ล่าสุด เสียงตั้งแต่ 50 Hz จึงได้ค่านิ่ง
struct Level(WindowMax);

impl Level {
    fn new(rate: f64) -> Self {
        Self(WindowMax::new((rate * 0.01) as usize))
    }

    fn push(&mut self, left: f64, right: f64) -> f64 {
        decibels(self.0.push(left.abs().max(right.abs())))
    }
}

fn scale(frame: &mut [f32; 2], by: f64) {
    for sample in frame {
        *sample = (f64::from(*sample) * by) as f32;
    }
}

pub(crate) struct Gate {
    rate: f64,
    level: Level,
    open_at: f64,
    close_at: f64,
    floor: f64,
    attack: f64,
    release: f64,
    hold: u64,
    /// จำนวน sample ที่ยังเปิดต่อหลังเสียงเบาลง 0 คือปิด
    left: u64,
    now: f64,
}

impl Gate {
    pub fn new(filter: &Filter, rate: f64) -> Self {
        let mut new = Self {
            rate,
            level: Level::new(rate),
            open_at: 0.0,
            close_at: 0.0,
            floor: 0.0,
            attack: 0.0,
            release: 0.0,
            hold: 0,
            left: 0,
            now: 0.0,
        };
        new.set(filter);
        new.now = new.floor;
        new
    }
}

impl Dsp for Gate {
    fn set(&mut self, f: &Filter) {
        self.open_at = f.value("threshold");
        self.close_at = self.open_at - f.value("hysteresis");
        self.floor = gain(-f.value("reduction"));
        self.attack = follow(f.value("attack"), self.rate);
        self.release = follow(f.value("release"), self.rate);
        self.hold = (f.value("hold") / 1000.0 * self.rate) as u64 + 1;
    }

    fn process(&mut self, samples: &mut [f32]) {
        for frame in samples.as_chunks_mut::<2>().0 {
            let level = self.level.push(frame[0].into(), frame[1].into());
            if level > self.open_at || (self.left > 0 && level > self.close_at) {
                self.left = self.hold;
            } else {
                self.left = self.left.saturating_sub(1);
            }
            let (target, speed) = if self.left > 0 {
                (1.0, self.attack)
            } else {
                (self.floor, self.release)
            };
            self.now += (target - self.now) * speed;
            scale(frame, self.now);
        }
    }
}

/// การเปลี่ยนความดังเป็น dB ที่ไล่ตามเป้าหมาย ลดลงด้วยความเร็วหนึ่ง กลับขึ้นด้วยอีกความเร็วหนึ่ง
#[derive(Default)]
struct Smooth {
    now: f64,
    down: f64,
    up: f64,
}

impl Smooth {
    fn next(&mut self, target: f64) -> f64 {
        let speed = if target < self.now {
            self.down
        } else {
            self.up
        };
        self.now += (target - self.now) * speed;
        self.now
    }
}

pub(crate) struct Expander {
    rate: f64,
    level: Level,
    threshold: f64,
    slope: f64,
    range: f64,
    change: Smooth,
}

impl Expander {
    pub fn new(filter: &Filter, rate: f64) -> Self {
        let mut new = Self {
            rate,
            level: Level::new(rate),
            threshold: 0.0,
            slope: 0.0,
            range: 0.0,
            change: Smooth::default(),
        };
        new.set(filter);
        new
    }
}

impl Dsp for Expander {
    fn set(&mut self, f: &Filter) {
        self.threshold = f.value("threshold");
        self.slope = f.value("ratio") - 1.0;
        self.range = f.value("range");
        // เสียงกลับมาดังเปิดด้วย Attack ส่วนเสียงที่เบาลงปิดด้วย Release
        self.change.up = follow(f.value("attack"), self.rate);
        self.change.down = follow(f.value("release"), self.rate);
    }

    fn process(&mut self, samples: &mut [f32]) {
        for frame in samples.as_chunks_mut::<2>().0 {
            let level = self.level.push(frame[0].into(), frame[1].into());
            let under = (level - self.threshold).min(0.0);
            let change = self.change.next((under * self.slope).max(-self.range));
            scale(frame, gain(change));
        }
    }
}

pub(crate) struct Compressor {
    rate: f64,
    level: Level,
    threshold: f64,
    /// ส่วนที่ลดต่อ 1 dB ที่เกิน
    slope: f64,
    knee: f64,
    makeup: f64,
    change: Smooth,
}

impl Compressor {
    pub fn new(filter: &Filter, rate: f64) -> Self {
        let mut new = Self {
            rate,
            level: Level::new(rate),
            threshold: 0.0,
            slope: 0.0,
            knee: 0.0,
            makeup: 0.0,
            change: Smooth::default(),
        };
        new.set(filter);
        new
    }

    fn reduction(&self, level: f64) -> f64 {
        let over = level - self.threshold;
        let half = self.knee / 2.0;
        if over <= -half {
            0.0
        } else if over < half {
            -self.slope * (over + half).powi(2) / (2.0 * self.knee)
        } else {
            -self.slope * over
        }
    }
}

impl Dsp for Compressor {
    fn set(&mut self, f: &Filter) {
        self.threshold = f.value("threshold");
        self.slope = 1.0 - 1.0 / f.value("ratio").max(1.0);
        self.knee = f.value("knee");
        self.makeup = f.value("makeup");
        self.change.down = follow(f.value("attack"), self.rate);
        self.change.up = follow(f.value("release"), self.rate);
    }

    fn process(&mut self, samples: &mut [f32]) {
        for frame in samples.as_chunks_mut::<2>().0 {
            let level = self.level.push(frame[0].into(), frame[1].into());
            let change = self.change.next(self.reduction(level));
            scale(frame, gain(change + self.makeup));
        }
    }
}

/// 5 ms
pub(crate) fn look_ahead(rate: f64) -> usize {
    (rate * 0.005) as usize
}

/// มองล่วงหน้า 5 ms แล้วค่อย ๆ ลดก่อนถึงยอดคลื่น จึงไม่เกินเพดานและไม่ตัดยอดคลื่นจนเสียงแตก
pub(crate) struct Limiter {
    rate: f64,
    ceiling: f64,
    release: f64,
    /// ส่วนที่ต้องลดมากที่สุดในช่วงที่มองเห็น
    needed: WindowMax,
    held: f64,
    /// ค่าใน `ahead` sample ล่าสุด และผลรวม ใช้หาค่าเฉลี่ย
    recent: VecDeque<f64>,
    sum: f64,
    delayed: VecDeque<[f32; 2]>,
    ahead: usize,
}

impl Limiter {
    pub fn new(filter: &Filter, rate: f64) -> Self {
        let ahead = look_ahead(rate);
        let mut new = Self {
            rate,
            ceiling: 1.0,
            release: 0.0,
            needed: WindowMax::new(ahead + 1),
            held: 0.0,
            recent: VecDeque::from(vec![0.0; ahead + 1]),
            sum: 0.0,
            delayed: VecDeque::from(vec![[0.0; 2]; ahead]),
            ahead,
        };
        new.set(filter);
        new
    }
}

impl Dsp for Limiter {
    fn set(&mut self, f: &Filter) {
        self.ceiling = gain(f.value("ceiling"));
        self.release = follow(f.value("release"), self.rate);
    }

    fn process(&mut self, samples: &mut [f32]) {
        let top = self.ceiling as f32;
        for frame in samples.as_chunks_mut::<2>().0 {
            let peak = f64::from(frame[0].abs().max(frame[1].abs()));
            // `cut` คือส่วนที่ต้องลด 0 คือไม่ลด
            let cut = if peak > self.ceiling {
                1.0 - self.ceiling / peak
            } else {
                0.0
            };
            let cut = self.needed.push(cut);
            self.held = if cut >= self.held {
                cut
            } else {
                self.held + (cut - self.held) * self.release
            };
            if self.held < 1e-6 {
                self.held = 0.0;
            }
            self.recent.push_back(self.held);
            self.sum += self.held - self.recent.pop_front().unwrap_or(0.0);
            if self.held == 0.0 && self.sum < 1e-9 {
                self.sum = 0.0;
            }
            let by = 1.0 - (self.sum / (self.ahead + 1) as f64).clamp(0.0, 1.0);
            self.delayed.push_back(*frame);
            *frame = self.delayed.pop_front().unwrap_or_default();
            scale(frame, by);
            // เผื่อการปัดเศษเท่านั้น ค่าที่คำนวณไม่เกินเพดานอยู่แล้ว
            frame.iter_mut().for_each(|s| *s = s.clamp(-top, top));
        }
    }

    fn latency(&self) -> usize {
        self.ahead
    }
}

/// ลดเฉพาะส่วนที่สูงกว่าความถี่ที่เลือก เมื่อส่วนนั้นดังเกิน Threshold
/// แบ่งเสียงแบบ Linkwitz-Riley ซึ่งสองส่วนรวมกันแล้วดังเท่าเดิมทุกความถี่
pub(crate) struct DeEsser {
    rate: f64,
    low: [Biquad; 2],
    high: [Biquad; 2],
    level: Level,
    threshold: f64,
    most: f64,
    change: Smooth,
}

impl DeEsser {
    pub fn new(filter: &Filter, rate: f64) -> Self {
        let mut new = Self {
            rate,
            low: Default::default(),
            high: Default::default(),
            level: Level::new(rate),
            threshold: 0.0,
            most: 0.0,
            change: Smooth {
                now: 0.0,
                down: follow(1.0, rate),
                up: follow(60.0, rate),
            },
        };
        new.set(filter);
        new
    }
}

impl Dsp for DeEsser {
    fn set(&mut self, f: &Filter) {
        let (q, frequency) = (std::f64::consts::FRAC_1_SQRT_2, f.value("frequency"));
        for band in &mut self.low {
            band.tune(Shape::LowPass, frequency, q, self.rate);
        }
        for band in &mut self.high {
            band.tune(Shape::HighPass, frequency, q, self.rate);
        }
        self.threshold = f.value("threshold");
        self.most = f.value("reduction");
    }

    fn process(&mut self, samples: &mut [f32]) {
        /// ส่วนที่ลดต่อ 1 dB ที่เกิน เท่ากับ Ratio 4:1
        const SLOPE: f64 = 0.75;
        for frame in samples.as_chunks_mut::<2>().0 {
            let input = [f64::from(frame[0]), f64::from(frame[1])];
            let split = |bands: &mut [Biquad; 2]| {
                [0, 1].map(|c| bands.iter_mut().fold(input[c], |x, band| band.tick(c, x)))
            };
            let (dull, sharp) = (split(&mut self.low), split(&mut self.high));
            let over = (self.level.push(sharp[0], sharp[1]) - self.threshold).max(0.0);
            let change = self.change.next((-over * SLOPE).max(-self.most));
            let kept = gain(change);
            for (c, sample) in frame.iter_mut().enumerate() {
                *sample = (dull[c] + sharp[c] * kept) as f32;
            }
        }
    }
}
