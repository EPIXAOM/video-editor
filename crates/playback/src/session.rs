//! การเล่นหนึ่งครั้ง ตั้งแต่กดเล่นจนหยุด

use crate::output::Output;
use crate::sound::{Metered, Mixing, feed};
use crate::{HEADER_LEN, PlaybackError, Stats};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, SyncSender, TryRecvError, channel, sync_channel};
use std::time::{Duration, Instant};
use ve_audio::Levels;
use ve_core::timeline::{Frame, NORMAL_SPEED};
use ve_core::{Project, Ticks};
use ve_media::FfmpegTools;
use ve_media::decode::FrameSize;
use ve_media::timeline_video::TimelineVideo;

/// ภาพที่ถอดรหัสล่วงหน้า ต้องนานพอสำหรับเปิดคลิปถัดไป
const VIDEO_AHEAD: usize = 24;
/// เสียงที่ผสมแล้วซึ่งรอออกลำโพง ยิ่งสั้นยิ่งได้ยินค่าที่ปรับเร็ว
const AUDIO_AHEAD_SECONDS: f64 = 0.1;
/// มาตรวัดเสียงเปลี่ยนไม่เกิน 30 ครั้งต่อวินาที
const METER_EVERY: Duration = Duration::from_millis(33);

type Problems = std::sync::mpsc::Sender<PlaybackError>;

struct Picture {
    index: Frame,
    /// เว้น `HEADER_LEN` byte แรกไว้
    message: Vec<u8>,
}

enum Clock {
    Audio(Output),
    /// ไม่มีการ์ดเสียง ยังดูภาพได้
    Wall {
        started: Option<Instant>,
        sample_rate: u32,
        /// ร้อยละของความเร็วปกติ
        speed: u32,
    },
}

impl Clock {
    fn sample_rate(&self) -> u32 {
        match self {
            Self::Audio(output) => output.sample_rate(),
            Self::Wall { sample_rate, .. } => *sample_rate,
        }
    }

    fn start(&mut self) -> Result<(), PlaybackError> {
        match self {
            Self::Audio(output) => output.start(),
            Self::Wall { started, .. } => {
                *started = Some(Instant::now());
                Ok(())
            }
        }
    }

    fn played(&mut self) -> Option<i64> {
        match self {
            Self::Audio(output) => output.played(),
            Self::Wall {
                started,
                sample_rate,
                speed,
            } => started.map(|s| {
                let factor = f64::from(*speed) / f64::from(NORMAL_SPEED);
                (s.elapsed().as_secs_f64() * f64::from(*sample_rate) * factor) as i64
            }),
        }
    }
}

pub enum Step {
    /// รอไม่เกินเวลานี้แล้วเรียกใหม่
    Wait(Duration),
    Show(Frame, Vec<u8>),
    Ended,
}

pub struct Session {
    project: Arc<Project>,
    from: Frame,
    clock: Clock,
    running: bool,
    pictures: Receiver<Picture>,
    pending: Option<Picture>,
    audio_ready: Receiver<()>,
    changes: Sender<Arc<Project>>,
    meters: Receiver<Metered>,
    next_meter: Option<Metered>,
    metered: Option<(Instant, Levels)>,
    problems: Receiver<PlaybackError>,
    shown: Option<Frame>,
    /// เวลาที่เฟรมแรกเริ่มดังหรือปรากฏ
    started: Option<Instant>,
    stats: Stats,
}

impl Session {
    /// `audio_delay` ไม่มีค่าคือเล่นแบบไม่มีเสียง
    pub fn start(
        tools: &FfmpegTools,
        project: Arc<Project>,
        video: TimelineVideo,
        size: FrameSize,
        from: Frame,
        audio_delay: Option<Duration>,
        speed: u32,
    ) -> Self {
        let (problem, problems) = channel();
        let (changes, changed) = channel();
        let (metered, meters) = channel();
        let (picture_out, pictures) = sync_channel(VIDEO_AHEAD);
        let (ready, audio_ready) = sync_channel(1);

        let end = project.end();
        let report = problem.clone();
        std::thread::spawn(move || decode_video(video, end, size, &picture_out, &report));

        // เล่นเร็วหรือช้ากว่าปกติไม่มีเสียง เพราะเปลี่ยนความเร็วเสียงแบบทันทีต้องใช้ตัวประมวลผลเสียงที่ยังไม่มี
        let output = match audio_delay {
            Some(delay) if speed == NORMAL_SPEED => {
                Output::open(AUDIO_AHEAD_SECONDS, delay).map(Some)
            }
            _ => Ok(None),
        };
        let wall = |sample_rate| Clock::Wall {
            started: None,
            sample_rate,
            speed,
        };
        let clock = match output {
            Ok(None) => wall(project.settings.sample_rate),
            Ok(Some((output, samples))) => {
                let rate = output.sample_rate();
                let mixing = Mixing::start(tools, &project, rate, from, changed, problem);
                std::thread::spawn(move || feed(mixing, samples, &ready, &metered));
                Clock::Audio(output)
            }
            Err(e) => {
                let _ = problem.send(e);
                wall(project.settings.sample_rate)
            }
        };
        Self {
            project,
            from,
            clock,
            running: false,
            pictures,
            pending: None,
            audio_ready,
            changes,
            meters,
            next_meter: None,
            metered: None,
            problems,
            shown: None,
            started: None,
            stats: Stats::default(),
        }
    }

    /// ใช้ค่าใหม่ของ Mixer และ Filter โดยไม่หยุดเล่น ส่วนอื่นของ Project ต้องเหมือนเดิม
    pub fn remix(&mut self, project: Arc<Project>) {
        // ส่งไม่ได้เมื่อไม่มีเสียงหรือเสียงจบแล้ว
        let _ = self.changes.send(project.clone());
        self.project = project;
    }

    /// ยอดคลื่นของเสียงที่ดังไปแล้วตั้งแต่ครั้งก่อน
    pub fn levels(&mut self) -> Option<Levels> {
        let played = self.clock.played().filter(|_| self.running)?;
        loop {
            if self.next_meter.is_none() {
                self.next_meter = self.meters.try_recv().ok();
            }
            let Some(next) = self.next_meter.take_if(|m| m.until <= played) else {
                break;
            };
            match &mut self.metered {
                Some((_, all)) => all.include(&next.levels),
                None => self.metered = Some((Instant::now(), next.levels)),
            }
        }
        let due = self
            .metered
            .take_if(|(since, _)| since.elapsed() >= METER_EVERY);
        due.map(|(_, levels)| levels)
    }

    pub fn problem(&self) -> Option<PlaybackError> {
        self.problems.try_recv().ok()
    }

    /// เฟรมล่าสุดที่แสดง
    pub fn frame(&self) -> Frame {
        self.shown.unwrap_or(self.from)
    }

    pub fn started(&self) -> Option<Instant> {
        self.started
    }

    pub fn stats(&self) -> Stats {
        let gaps = match &self.clock {
            Clock::Audio(output) => output.gaps(),
            Clock::Wall { .. } => 0,
        };
        Stats { gaps, ..self.stats }
    }

    pub fn step(&mut self) -> Result<Step, PlaybackError> {
        const POLL: Duration = Duration::from_millis(4);
        if let Clock::Audio(output) = &self.clock
            && output.is_lost()
        {
            return Err(PlaybackError::Device("device was disconnected".into()));
        }
        if !self.running {
            if self.pending.is_none() {
                self.pending = self.pictures.try_recv().ok();
            }
            let silent = matches!(self.clock, Clock::Wall { .. });
            // ฝั่งเสียงจบไปแล้ว (Disconnected) ก็ถือว่าพร้อม
            let waiting = || self.audio_ready.try_recv() == Err(TryRecvError::Empty);
            if self.pending.is_none() || (!silent && waiting()) {
                return Ok(Step::Wait(POLL));
            }
            self.clock.start()?;
            self.running = true;
        }
        let Some(played) = self.clock.played() else {
            return Ok(Step::Wait(POLL));
        };
        let rate = self.project.settings.frame_rate;
        let sample_rate = self.clock.sample_rate();
        if self.started.is_none() {
            let since = Duration::from_secs_f64(played as f64 / f64::from(sample_rate));
            self.started = Instant::now().checked_sub(since);
        }
        let position = rate.samples(self.from, sample_rate) + played;
        let ticks = Ticks::PER_SECOND / i64::from(sample_rate) * position;
        let due = rate.frames(Ticks(ticks)).max(self.from);
        if due >= self.project.end() {
            return Ok(Step::Ended);
        }

        let mut newest = None;
        loop {
            if self.pending.is_none() {
                self.pending = self.pictures.try_recv().ok();
            }
            match self.pending.take() {
                Some(p) if p.index <= due => newest = Some(p),
                later => {
                    self.pending = later;
                    break;
                }
            }
        }
        let Some(picture) = newest else {
            let next = rate.samples(due + 1, sample_rate) - position;
            let wait = Duration::from_secs_f64(next.max(0) as f64 / f64::from(sample_rate));
            return Ok(Step::Wait(wait.clamp(Duration::from_millis(1), POLL)));
        };
        let expected = self.shown.map_or(self.from, |f| f + 1);
        self.stats.shown += 1;
        self.stats.skipped += u64::try_from(picture.index - expected).unwrap_or(0);
        self.stats.worst_late = self.stats.worst_late.max(due - picture.index);
        self.shown = Some(picture.index);
        Ok(Step::Show(picture.index, picture.message))
    }
}

fn decode_video(
    mut video: TimelineVideo,
    end: Frame,
    size: FrameSize,
    out: &SyncSender<Picture>,
    problem: &Problems,
) {
    while video.position() < end {
        let index = video.position();
        let mut message = Vec::with_capacity(HEADER_LEN + size.yuv420_len());
        message.resize(HEADER_LEN, 0);
        if let Err(e) = video.read_into(&mut message) {
            let _ = problem.send(e.into());
        }
        // ส่งไม่ได้แปลว่าหยุดเล่นแล้ว
        if out.send(Picture { index, message }).is_err() {
            return;
        }
    }
}
