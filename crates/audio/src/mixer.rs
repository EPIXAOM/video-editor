//! ผสมทุก track: Gain ก่อน Filter → Filter → Pan → ระดับเสียง → Master

use crate::{CHANNELS, Dsp, build, gain, latency, memory};
use ve_core::Project;
use ve_core::audio::{Filter, INPUT_RANGE, gain_of};
use ve_core::timeline::{Track, TrackId, TrackKind};

/// ค่าที่ไล่ไปหาเป้าหมายใน 10 ms ปรับระหว่างเล่นจึงไม่มีเสียงแกรก ถ้าไม่ปรับค่าจะคงที่พอดี
struct Ramp {
    now: f32,
    target: f32,
    step: f32,
    left: u32,
}

impl Ramp {
    fn new(value: f32) -> Self {
        Self {
            now: value,
            target: value,
            step: 0.0,
            left: 0,
        }
    }

    fn set(&mut self, target: f32, rate: u32) {
        if target != self.target {
            self.left = (rate / 100).max(1);
            self.target = target;
            self.step = (target - self.now) / self.left as f32;
        }
    }

    #[inline]
    fn next(&mut self) -> f32 {
        if self.left > 0 {
            self.left -= 1;
            self.now = if self.left == 0 {
                self.target
            } else {
                self.now + self.step
            };
        }
        self.now
    }
}

pub(crate) struct Gain {
    rate: u32,
    by: Ramp,
}

impl Gain {
    pub fn new(filter: &Filter, rate: f64) -> Self {
        Self {
            rate: rate as u32,
            by: Ramp::new(gain(filter.value("gain")) as f32),
        }
    }
}

impl Dsp for Gain {
    fn set(&mut self, filter: &Filter) {
        self.by.set(gain(filter.value("gain")) as f32, self.rate);
    }

    fn process(&mut self, samples: &mut [f32]) {
        for frame in samples.as_chunks_mut::<2>().0 {
            let by = self.by.next();
            frame.iter_mut().for_each(|s| *s *= by);
        }
    }
}

struct Chain {
    rate: u32,
    filters: Vec<(Filter, Box<dyn Dsp>)>,
    /// ชุดใหม่ที่รอสลับเมื่อเสียงเบาลงสุด กันเสียงแกรกตอนเพิ่ม ลบ หรือสลับลำดับ
    next: Option<Vec<Filter>>,
    fade: Ramp,
}

fn latency_of(filters: &[Filter], rate: u32) -> usize {
    let on = filters.iter().filter(|f| f.enabled);
    on.map(|f| latency(f, rate)).sum()
}

impl Chain {
    fn new(filters: &[Filter], rate: u32) -> Self {
        Self {
            rate,
            filters: filters
                .iter()
                .map(|f| (f.clone(), build(f, rate)))
                .collect(),
            next: None,
            fade: Ramp::new(1.0),
        }
    }

    fn latency(&self) -> usize {
        let on = self.filters.iter().filter(|(f, _)| f.enabled);
        on.map(|(_, d)| d.latency()).sum()
    }

    fn update(&mut self, filters: &[Filter]) {
        let shape = |f: &Filter| (f.id, f.kind, f.enabled);
        let same = self.next.is_none()
            && self.filters.len() == filters.len()
            && self
                .filters
                .iter()
                .zip(filters)
                .all(|((a, _), b)| shape(a) == shape(b));
        if !same {
            self.next = Some(filters.to_vec());
            self.fade.set(0.0, self.rate);
            return;
        }
        for ((old, dsp), new) in self.filters.iter_mut().zip(filters) {
            if old != new {
                dsp.set(new);
                *old = new.clone();
            }
        }
    }

    /// ตัวที่ยังเปิดอยู่เหมือนเดิมใช้สถานะต่อ เช่นเสียงก้องที่ยังไม่จบ
    fn swap(&mut self, filters: Vec<Filter>) {
        let mut old = std::mem::take(&mut self.filters);
        for new in filters {
            let kept = old
                .iter()
                .position(|(f, _)| f.id == new.id && f.kind == new.kind && f.enabled);
            let dsp = match kept {
                Some(index) => {
                    let (_, mut dsp) = old.swap_remove(index);
                    dsp.set(&new);
                    dsp
                }
                None => build(&new, self.rate),
            };
            self.filters.push((new, dsp));
        }
    }

    fn run(&mut self, samples: &mut [f32]) {
        for (_, dsp) in self.filters.iter_mut().filter(|(f, _)| f.enabled) {
            dsp.process(samples);
        }
    }

    fn process(&mut self, mut samples: &mut [f32]) {
        while self.next.is_some() || self.fade.left > 0 {
            if self.fade.left == 0
                && let Some(next) = self.next.take()
            {
                self.swap(next);
                self.fade.set(1.0, self.rate);
            }
            if samples.is_empty() {
                return;
            }
            let size = samples.len().min(self.fade.left as usize * CHANNELS);
            let (part, rest) = std::mem::take(&mut samples).split_at_mut(size);
            self.run(part);
            for frame in part.as_chunks_mut::<2>().0 {
                let by = self.fade.next();
                frame.iter_mut().for_each(|s| *s *= by);
            }
            samples = rest;
        }
        self.run(samples);
    }
}

struct Strip {
    input: Ramp,
    chain: Chain,
    /// ระดับเสียงรวมกับ Pan และการปิดเสียง ของข้างซ้ายและขวา
    sides: [Ramp; 2],
}

/// Pan แบบสมดุล: ตรงกลางไม่เปลี่ยนเสียง ไปข้างหนึ่งคือเบาอีกข้างลงจนเงียบ
fn sides(track: &Track, audible: bool) -> [f32; 2] {
    let gain = if audible { track.gain() } else { 0.0 };
    let pan = track.pan / 100.0;
    [gain * (1.0 - pan).min(1.0), gain * (1.0 + pan).min(1.0)]
}

fn input_gain(track: &Track) -> f32 {
    // ปรับลงสุดไม่ใช่ความเงียบ ต่างจากระดับเสียง
    let db = track
        .input_db
        .clamp(*INPUT_RANGE.start(), *INPUT_RANGE.end());
    10f32.powf(db / 20.0)
}

impl Strip {
    fn new(input: f32, filters: &[Filter], sides: [f32; 2], rate: u32) -> Self {
        Self {
            input: Ramp::new(input),
            chain: Chain::new(filters, rate),
            sides: sides.map(Ramp::new),
        }
    }

    fn update(&mut self, input: f32, filters: &[Filter], sides: [f32; 2], rate: u32) {
        self.input.set(input, rate);
        self.chain.update(filters);
        self.sides
            .iter_mut()
            .zip(sides)
            .for_each(|(r, v)| r.set(v, rate));
    }

    /// คืนยอดคลื่นของซ้ายและขวาหลังปรับทุกอย่าง
    fn process(&mut self, samples: &mut [f32]) -> [f32; 2] {
        for frame in samples.as_chunks_mut::<2>().0 {
            let by = self.input.next();
            for sample in frame {
                // ไฟล์เสียงที่เสียอาจมีค่าที่ไม่ใช่ตัวเลข ซึ่งจะค้างอยู่ใน Filter ตลอดไป
                *sample = if sample.is_finite() {
                    *sample * by
                } else {
                    0.0
                };
            }
        }
        self.chain.process(samples);
        let mut peaks = [0.0_f32; 2];
        for frame in samples.as_chunks_mut::<2>().0 {
            for c in 0..CHANNELS {
                frame[c] *= self.sides[c].next();
                peaks[c] = peaks[c].max(frame[c].abs());
            }
        }
        peaks
    }
}

/// ยอดคลื่นซ้ายขวาของแต่ละ track ตามลำดับใน Project และของ Master 1.0 คือเต็มที่
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Levels {
    pub tracks: Vec<[f32; 2]>,
    pub master: [f32; 2],
}

impl Levels {
    /// รวมช่วงถัดไป เหลือค่าที่สูงกว่า
    pub fn include(&mut self, other: &Self) {
        let mine = self.tracks.iter_mut().chain([&mut self.master]);
        for (a, b) in mine.zip(other.tracks.iter().chain([&other.master])) {
            *a = [a[0].max(b[0]), a[1].max(b[1])];
        }
    }
}

/// ต้องอ่านเสียงของแต่ละ track จากตรงไหน และทิ้งเสียงที่ออกมาช่วงแรกเท่าไร
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// ตำแหน่ง sample เริ่มของแต่ละ track เสียง ก่อน 0 คือความเงียบ
    pub starts: Vec<i64>,
    pub discard: usize,
}

pub struct Mixer {
    rate: u32,
    tracks: Vec<(TrackId, Strip)>,
    master: Strip,
    /// เวลาที่ Filter ต้องใช้ก่อนให้เสียงเหมือนเล่นมาจากต้น เป็น sample
    memory: i64,
}

/// track เสียงทั้งหมด รวมที่ปิดเสียง เรียงตามลำดับใน Project
pub(crate) fn sound_tracks(project: &Project) -> impl Iterator<Item = &Track> {
    project.tracks.iter().filter(|t| t.kind == TrackKind::Audio)
}

impl Mixer {
    pub fn new(project: &Project, rate: u32) -> Self {
        let audible: Vec<TrackId> = project.audible().map(|t| t.id).collect();
        let tracks = sound_tracks(project).map(|t| {
            let sides = sides(t, audible.contains(&t.id));
            (t.id, Strip::new(input_gain(t), &t.filters, sides, rate))
        });
        let master = gain_of(project.master.gain_db);
        let longest = |filters: &[Filter]| {
            let on = filters.iter().filter(|f| f.enabled);
            on.map(memory).fold(0.0, f64::max)
        };
        let of_tracks = sound_tracks(project).map(|t| longest(&t.filters));
        let seconds = of_tracks.fold(0.0, f64::max) + longest(&project.master.filters);
        Self {
            rate,
            tracks: tracks.collect(),
            master: Strip::new(1.0, &project.master.filters, [master; 2], rate),
            memory: (seconds * f64::from(rate)) as i64,
        }
    }

    pub fn tracks(&self) -> usize {
        self.tracks.len()
    }

    /// Filter บางตัวให้เสียงออกช้า แต่ละ track จึงเริ่มอ่านก่อนไม่เท่ากัน เพื่อให้เสียงออกตรงภาพและตรงกัน
    pub fn plan(&self, from: i64) -> Plan {
        // เริ่มที่ขอบ 10 ms เดียวกับการเล่นจากต้น เพราะตัวลดเสียงรบกวนทำงานทีละ 10 ms
        let block = i64::from(self.rate / 100).max(1);
        let start = if self.memory == 0 {
            from
        } else {
            (from - self.memory).max(0) / block * block
        };
        let latencies: Vec<usize> = self.tracks.iter().map(|(_, s)| s.chain.latency()).collect();
        let most = latencies.iter().copied().max().unwrap_or(0);
        Plan {
            starts: latencies
                .iter()
                .map(|l| start + *l as i64 - most as i64)
                .collect(),
            discard: (from - start) as usize + most + self.master.chain.latency(),
        }
    }

    /// ใช้ค่าใหม่ทันที คืน false โดยไม่เปลี่ยนอะไร ถ้าต้องเริ่มอ่านเสียงใหม่
    /// (track ต่างจากเดิม หรือ Filter ชุดใหม่ให้เสียงออกช้าไม่เท่าเดิม)
    pub fn update(&mut self, project: &Project) -> bool {
        let tracks: Vec<&Track> = sound_tracks(project).collect();
        let fits = |strip: &Strip, filters: &[Filter]| {
            let current = match &strip.chain.next {
                Some(next) => latency_of(next, self.rate),
                None => strip.chain.latency(),
            };
            current == latency_of(filters, self.rate)
        };
        let same = tracks.len() == self.tracks.len()
            && tracks
                .iter()
                .zip(&self.tracks)
                .all(|(t, (id, strip))| t.id == *id && fits(strip, &t.filters))
            && fits(&self.master, &project.master.filters);
        if !same {
            return false;
        }
        let audible: Vec<TrackId> = project.audible().map(|t| t.id).collect();
        for (t, (_, strip)) in tracks.iter().zip(&mut self.tracks) {
            let sides = sides(t, audible.contains(&t.id));
            strip.update(input_gain(t), &t.filters, sides, self.rate);
        }
        let master = gain_of(project.master.gain_db);
        self.master
            .update(1.0, &project.master.filters, [master; 2], self.rate);
        true
    }

    /// `input` คือเสียงของแต่ละ track ต่อกัน track ละเท่ากับ `out` ใช้เป็นที่ทำงานและถูกเขียนทับ
    pub fn process(&mut self, input: &mut [f32], out: &mut [f32], levels: &mut Levels) {
        out.fill(0.0);
        levels.tracks.resize(self.tracks.len(), [0.0; 2]);
        let parts = input.chunks_mut(out.len().max(1));
        for (((_, strip), part), level) in self.tracks.iter_mut().zip(parts).zip(&mut levels.tracks)
        {
            *level = strip.process(part);
            out.iter_mut().zip(part).for_each(|(o, s)| *o += *s);
        }
        levels.master = self.master.process(out);
    }
}

/// ใช้ [`Mixer::update`] ได้ เพราะ Filter ให้เสียงออกช้าเท่าเดิมทุก track
pub fn same_timing(old: &Project, new: &Project) -> bool {
    // ค่าหน่วงเป็น 0 หรือไม่เป็น 0 เหมือนกันทุกความถี่สุ่ม
    let late = |filters: &[Filter]| latency_of(filters, 48_000);
    late(&old.master.filters) == late(&new.master.filters)
        && sound_tracks(old)
            .zip(sound_tracks(new))
            .all(|(a, b)| late(&a.filters) == late(&b.filters))
}

/// ต่างกันเฉพาะค่าใน Mixer จึงใช้เสียงที่ถอดรหัสไว้แล้วต่อได้
pub fn same_sources(old: &Project, new: &Project) -> bool {
    old.settings == new.settings
        && old.tracks.len() == new.tracks.len()
        && old.tracks.iter().zip(&new.tracks).all(|(a, b)| {
            (a.id, a.kind, a.hidden) == (b.id, b.kind, b.hidden) && a.clips == b.clips
        })
}
