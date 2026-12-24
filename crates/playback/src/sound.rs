//! เสียงระหว่างเล่น แยกเป็นสองขั้น: ถอดรหัสล่วงหน้านาน ๆ เพื่อไม่ให้ขาด
//! แล้วจึงผ่าน Filter และผสมก่อนออกลำโพงเพียงเล็กน้อย ปรับ Mixer แล้วจึงได้ยินเกือบทันที

use crate::PlaybackError;
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, SyncSender};
use std::time::Duration;
use ve_audio::{CHANNELS, Levels, Mixer};
use ve_core::Project;
use ve_core::timeline::Frame;
use ve_media::FfmpegTools;
use ve_media::timeline_audio::TrackSounds;

/// เสียงที่ถอดรหัสไว้ล่วงหน้า
const DECODED_SECONDS: f64 = 1.5;
/// เสียงที่ถอดรหัสแล้วซึ่งต้องมีก่อนเริ่มเล่น
const READY_SECONDS: f64 = 0.3;

/// เสียงหนึ่งก้อน (10 ms) ที่ผสมเสร็จ
pub struct Mixed<'a> {
    pub samples: &'a [f32],
    pub levels: &'a Levels,
}

/// ก้อนเสียงขนาดเท่ากันทุกก้อนยกเว้นก้อนสุดท้าย ทั้งสองขั้นแบ่งเหมือนกันจึงใช้คิวเดียวได้
fn blocks(total: usize, block: usize) -> impl Iterator<Item = usize> {
    (0..total.div_ceil(block)).map(move |i| block.min(total - i * block))
}

fn decode(
    mut sounds: TrackSounds,
    total: usize,
    block: usize,
    mut out: Producer<f32>,
    problem: &Sender<PlaybackError>,
) {
    let mut samples = Vec::new();
    for frames in blocks(total, block) {
        samples.resize(frames * CHANNELS * sounds.tracks(), 0.0);
        if let Err(e) = sounds.read(&mut samples) {
            let _ = problem.send(e.into());
        }
        while out.push_entire_slice(&samples).is_err() {
            if out.is_abandoned() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// เตรียมเสียงตั้งแต่เฟรม `from` จนจบ Timeline ที่ความถี่สุ่ม `rate`
pub struct Mixing {
    mixer: Mixer,
    raw: Consumer<f32>,
    tracks: usize,
    total: usize,
    discard: usize,
    block: usize,
    enough: usize,
    changes: Receiver<Arc<Project>>,
}

impl Mixing {
    /// เริ่มถอดรหัสทันทีใน thread ของตัวเอง
    pub fn start(
        tools: &FfmpegTools,
        project: &Arc<Project>,
        rate: u32,
        from: Frame,
        changes: Receiver<Arc<Project>>,
        problem: Sender<PlaybackError>,
    ) -> Self {
        let samples = |frame| project.settings.frame_rate.samples(frame, rate);
        let mixer = Mixer::new(project, rate);
        let plan = mixer.plan(samples(from));
        let left = usize::try_from(samples(project.end()) - samples(from)).unwrap_or(0);
        let total = if left == 0 { 0 } else { left + plan.discard };
        // ปรับค่าในขณะเล่นมีผลทุก 10 ms
        let block = (rate as usize / 100).max(1);
        let sounds = TrackSounds::new(tools.clone(), project.clone(), rate, &plan.starts, true);
        let tracks = sounds.tracks();
        let length = |seconds: f64| (seconds * f64::from(rate)) as usize * CHANNELS * tracks;
        let (out, raw) = RingBuffer::new(length(DECODED_SECONDS).max(1));
        std::thread::spawn(move || decode(sounds, total, block, out, &problem));
        Self {
            mixer,
            raw,
            tracks,
            total,
            discard: plan.discard,
            block,
            enough: length(READY_SECONDS),
            changes,
        }
    }

    /// ถอดรหัสล่วงหน้าพอเริ่มเล่นได้โดยไม่ขาด
    pub fn decoded_enough(&self) -> bool {
        self.raw.slots() >= self.enough || self.raw.is_abandoned()
    }

    /// ผสมจนจบ ส่งทีละก้อนให้ `out` ซึ่งคืน false เมื่อเลิกเล่น
    pub fn run(mut self, mut out: impl FnMut(&Self, &Mixed) -> bool) {
        let mut raw = Vec::new();
        let mut mixed = Vec::new();
        let mut levels = Levels::default();
        let mut discard = self.discard;
        for frames in blocks(self.total, self.block) {
            raw.resize(frames * CHANNELS * self.tracks, 0.0);
            mixed.resize(frames * CHANNELS, 0.0);
            while self.raw.pop_entire_slice(&mut raw).is_err() {
                // thread ถอดรหัสหยุดไปแล้ว ข้อมูลที่เหลือไม่พอหนึ่งก้อน
                if self.raw.is_abandoned() && self.raw.slots() < raw.len() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            if let Some(project) = self.changes.try_iter().last() {
                self.mixer.update(&project);
            }
            self.mixer.process(&mut raw, &mut mixed, &mut levels);
            let skipped = discard.min(frames);
            discard -= skipped;
            let samples = &mixed[skipped * CHANNELS..];
            let levels = &levels;
            if !samples.is_empty() && !out(&self, &Mixed { samples, levels }) {
                return;
            }
        }
    }
}

/// ยอดคลื่นของเสียงที่ออกก่อน sample ที่ `until`
pub struct Metered {
    pub until: i64,
    pub levels: Levels,
}

/// ป้อนเสียงให้การ์ดเสียงจนจบหรือจนเลิกเล่น
pub fn feed(
    mixing: Mixing,
    mut feed: crate::output::Feed,
    ready: &SyncSender<()>,
    meters: &Sender<Metered>,
) {
    raise_priority();
    let mut until = 0;
    mixing.run(|mixing, mixed| {
        until += (mixed.samples.len() / CHANNELS) as i64;
        let levels = mixed.levels.clone();
        let _ = meters.send(Metered { until, levels });
        while feed.samples.push_entire_slice(mixed.samples).is_err() {
            if feed.samples.is_abandoned() {
                return false;
            }
            // คิวของการ์ดเสียงเต็มแล้ว
            if mixing.decoded_enough() {
                let _ = ready.try_send(());
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        true
    });
    feed.finish();
    let _ = ready.try_send(());
}

/// คิวของการ์ดเสียงสั้น งานอื่นของเครื่องจึงต้องไม่แย่งเวลาไป
#[cfg(windows)]
fn raise_priority() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
    };
    // SAFETY: ค่าที่ได้จาก GetCurrentThread ใช้ได้เสมอใน thread นี้
    if unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) } == 0 {
        tracing::warn!("could not raise the priority of the sound thread");
    }
}

#[cfg(not(windows))]
fn raise_priority() {}

/// เสียงทั้งหมดที่ Preview จะเล่นที่ความถี่สุ่มของ Project ใช้ตรวจว่าตรงกับ Export
pub fn mixed_sound(
    tools: &FfmpegTools,
    project: &Arc<Project>,
    from: Frame,
) -> Result<Vec<f32>, PlaybackError> {
    let (problem, problems) = std::sync::mpsc::channel();
    let (_keep, changes) = std::sync::mpsc::channel();
    let rate = project.settings.sample_rate;
    let mut all = Vec::new();
    Mixing::start(tools, project, rate, from, changes, problem).run(|_, mixed| {
        all.extend_from_slice(mixed.samples);
        true
    });
    problems.iter().next().map_or(Ok(all), Err)
}
