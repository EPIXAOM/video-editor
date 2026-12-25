use crate::session::{Session, Step};
use crate::{Event, HEADER_LEN, MAX_SPEED, MIN_SPEED, PlaybackError, PreviewSource, Stats};
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvError, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use ve_audio::{same_sources, same_timing};
use ve_core::Project;
use ve_core::timeline::{Frame, NORMAL_SPEED, TrackKind};
use ve_media::FfmpegTools;
use ve_media::decode::FrameSize;
use ve_media::timeline_video::{Compare, TimelineVideo};

pub type Sink = Box<dyn Fn(Event) + Send>;

enum Message {
    Attach(Sink),
    Project(Option<Arc<Project>>),
    Play {
        from: Frame,
        token: u32,
    },
    Pause,
    AudioDelay(Duration),
    Speed(u32),
    Silent(bool),
    Preview(PreviewSource),
    /// วาดภาพที่หยุดอยู่ใหม่
    Redraw,
    Seek {
        frame: Frame,
        token: u32,
    },
}

/// สั่งงาน thread ที่เล่นภาพและเสียง ทุกคำสั่งกลับทันที ผลจะมาทาง `Sink`
#[derive(Clone)]
pub struct Player {
    sender: Sender<Message>,
    compare: Compare,
    started: Started,
}

/// token ของการเล่นล่าสุดที่เริ่มดังแล้ว และเวลาที่เฟรมแรกปรากฏ
type Started = Arc<Mutex<Option<(u32, Instant)>>>;

impl Player {
    /// `tools` เป็น None เมื่อไม่พบ FFmpeg คำสั่งทั้งหมดจะไม่มีผล
    pub fn new(tools: Option<FfmpegTools>) -> Self {
        let (sender, receiver) = channel();
        let compare = Compare::default();
        let started = Started::default();
        if let Some(tools) = tools {
            let compare = compare.clone();
            let started = started.clone();
            std::thread::spawn(move || Engine::new(tools, compare, started).run(&receiver));
        }
        Self {
            sender,
            compare,
            started,
        }
    }

    fn send(&self, message: Message) {
        // ส่งไม่ได้เมื่อไม่มี FFmpeg ซึ่งแจ้งผู้ใช้ไปแล้วตอนเปิดไฟล์
        let _ = self.sender.send(message);
    }

    pub fn attach(&self, sink: Sink) {
        self.send(Message::Attach(sink));
    }

    pub fn set_project(&self, project: Option<Arc<Project>>) {
        self.send(Message::Project(project));
    }

    pub fn play(&self, from: Frame, token: u32) {
        self.send(Message::Play { from, token });
    }

    pub fn pause(&self) {
        self.send(Message::Pause);
    }

    /// ชดเชยเสียงที่ออกช้ากว่าที่ Windows รายงาน มีผลเมื่อเริ่มเล่นครั้งถัดไป
    pub fn set_audio_delay(&self, delay: Duration) {
        self.send(Message::AudioDelay(delay));
    }

    /// ร้อยละของความเร็วปกติ มีผลเมื่อเริ่มเล่นครั้งถัดไป ถ้าไม่ใช่ 100 จะไม่มีเสียง
    pub fn set_speed(&self, speed: u32) {
        self.send(Message::Speed(speed));
    }

    /// ถ้ากำลังเล่นอยู่จะเล่นต่อจากตำแหน่งเดิม
    /// เล่นโดยไม่มีเสียงของ Timeline ใช้ตอนอัดเสียงพากย์โดยไม่ใส่หูฟัง
    pub fn set_silent(&self, silent: bool) {
        self.send(Message::Silent(silent));
    }

    /// เวลาที่เฟรมแรกของการเล่นด้วย `token` ปรากฏ None ถ้ายังไม่เริ่มหรือไม่ใช่การเล่นล่าสุด
    pub fn started(&self, token: u32) -> Option<Instant> {
        let started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
        started.filter(|(t, _)| *t == token).map(|(_, at)| at)
    }

    pub fn set_preview(&self, source: PreviewSource) {
        self.send(Message::Preview(source));
    }

    /// ส่วนซ้ายของจอที่แสดงภาพก่อนปรับสี 0 คือปิด 1 คือทั้งจอ มีผลทันทีแม้กำลังเล่น
    pub fn set_compare(&self, split: f64) {
        self.compare.set(split);
        self.send(Message::Redraw);
    }

    pub fn seek(&self, frame: Frame, token: u32) {
        self.send(Message::Seek { frame, token });
    }
}

struct Engine {
    tools: FfmpegTools,
    sink: Sink,
    project: Option<Arc<Project>>,
    frame: Frame,
    token: u32,
    playing: bool,
    session: Option<Session>,
    /// ภาพหรือตำแหน่งไม่ตรงกับที่แสดงอยู่ ต้องเริ่มใหม่
    stale: bool,
    stats: Stats,
    audio_delay: Duration,
    speed: u32,
    silent: bool,
    started: Started,
    preview: PreviewSource,
    /// ขนาดของภาพที่กำลังเล่น
    size: Option<FrameSize>,
    /// ภาพที่แสดงตอนหยุดเล่น เก็บชั้นที่ถอดรหัสแล้วไว้ ลากค่าภาพจึงวาดใหม่ได้ทันที
    still: Option<Still>,
    compare: Compare,
}

struct Still {
    video: TimelineVideo,
    frame: Frame,
    size: FrameSize,
    preview: PreviewSource,
}

impl Engine {
    fn new(tools: FfmpegTools, compare: Compare, started: Started) -> Self {
        Self {
            tools,
            sink: Box::new(|_| {}),
            project: None,
            frame: 0,
            token: 0,
            playing: false,
            session: None,
            stale: false,
            stats: Stats::default(),
            audio_delay: Duration::ZERO,
            speed: NORMAL_SPEED,
            silent: false,
            started,
            preview: PreviewSource::default(),
            size: None,
            still: None,
            compare,
        }
    }

    fn run(&mut self, messages: &Receiver<Message>) {
        loop {
            if self.session.is_none() {
                match messages.recv() {
                    Ok(message) => self.accept(message),
                    Err(RecvError) => return,
                }
            }
            // ลาก Playhead เร็ว ๆ จะมีหลายคำสั่งรออยู่ ใช้เฉพาะผลสุดท้าย
            loop {
                match messages.try_recv() {
                    Ok(message) => self.accept(message),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return,
                }
            }
            if self.stale {
                self.stale = false;
                self.refresh();
            }
            self.advance();
        }
    }

    fn accept(&mut self, message: Message) {
        match message {
            Message::Attach(sink) => {
                self.sink = sink;
                self.stale = true;
            }
            Message::Project(project) => {
                let same = match (&self.project, &project) {
                    (Some(a), Some(b)) => {
                        // ปรับ Mixer ภาพที่แสดงยังใช้ได้ และเสียงปรับได้ทั้งที่กำลังเล่น
                        let same = same_sources(a, b) && !relinked(a, b);
                        let live = same_timing(a, b);
                        if let Some(session) = self.session.as_mut().filter(|_| same && live) {
                            session.remix(b.clone());
                        }
                        same && (live || self.session.is_none())
                    }
                    (a, b) => a.is_none() && b.is_none(),
                };
                self.keep_position();
                if project.is_none() {
                    (self.frame, self.playing) = (0, false);
                    self.still = None;
                }
                if let (Some(a), Some(b)) = (&self.project, &project) {
                    // Playhead อยู่ ณ เวลาเดิมเมื่อเปลี่ยนอัตราเฟรม
                    let (old, new) = (a.settings.frame_rate, b.settings.frame_rate);
                    if old != new {
                        self.frame = new.nearest(old, self.frame);
                    }
                }
                // นำเข้าไฟล์ระหว่างเล่นต้องไม่ทำให้สะดุด
                self.stale |= !same;
                self.project = project;
            }
            Message::Play { from, token } => {
                (self.frame, self.token) = (from, token);
                self.playing = true;
                self.stale = true;
            }
            Message::Pause => {
                self.keep_position();
                self.playing = false;
                if self.session.take().is_some() {
                    self.report();
                }
            }
            Message::AudioDelay(delay) => self.audio_delay = delay,
            Message::Speed(speed) => self.speed = speed.clamp(MIN_SPEED, MAX_SPEED),
            Message::Silent(silent) => self.silent = silent,
            Message::Preview(source) => {
                if self.preview != source {
                    self.keep_position();
                    self.preview = source;
                    self.stale = true;
                }
            }
            // ระหว่างเล่น เฟรมถัดไปใช้ค่าใหม่เองอยู่แล้ว
            Message::Redraw => self.stale |= self.session.is_none(),
            Message::Seek { frame, token } => {
                (self.frame, self.token) = (frame, token);
                self.session = None;
                self.stale = true;
            }
        }
    }

    fn keep_position(&mut self) {
        if let Some(session) = &self.session {
            self.frame = session.frame();
            self.stats = session.stats();
        }
    }

    fn refresh(&mut self) {
        self.session = None;
        let Some(project) = self.project.clone() else {
            self.playing = false;
            self.frame = 0;
            return;
        };
        let end = project.end();
        self.frame = self.frame.clamp(0, end);
        let size = FrameSize::preview(&project.settings, self.preview.quality);
        self.size = Some(size);
        if self.playing && self.frame >= end {
            self.playing = false;
        }
        if self.playing {
            self.still = None;
            self.stats = Stats::default();
            self.report();
            let video = self.open(project.clone(), size, self.frame);
            self.session = Some(Session::start(
                &self.tools,
                project,
                video,
                size,
                self.frame,
                (!self.silent).then_some(self.audio_delay),
                self.speed,
            ));
        } else {
            // แจ้งก่อนถอดรหัสภาพ ซึ่งอาจใช้เวลา
            self.report();
            self.show_still(project, size);
        }
    }

    fn open(&self, project: Arc<Project>, size: FrameSize, frame: Frame) -> TimelineVideo {
        TimelineVideo::new(self.tools.clone(), project, size, frame)
            .with_proxies(self.preview.proxies.clone())
            .with_compare(self.compare.clone())
    }

    fn show_still(&mut self, project: Arc<Project>, size: FrameSize) {
        // ท้าย Timeline ให้เห็นเฟรมสุดท้าย ไม่ใช่ภาพดำ
        let frame = self.frame.min(project.end() - 1).max(0);
        let mut message = vec![0; HEADER_LEN];
        if let Some(still) = &mut self.still
            && (still.frame, still.size) == (frame, size)
            && still.preview == self.preview
        {
            match still.video.recompose(project.clone(), &mut message) {
                Ok(true) => return self.show(self.frame, message, size),
                Ok(false) => {}
                Err(e) => {
                    self.problem(e.into());
                    return self.show(self.frame, message, size);
                }
            }
        }
        let mut video = self.open(project, size, frame);
        if let Err(e) = video.read_into(&mut message) {
            self.problem(e.into());
        }
        // ไม่ให้ FFmpeg ค้างล็อกไฟล์ระหว่างหยุดเล่น
        video.release();
        self.still = Some(Still {
            video,
            frame,
            size,
            preview: self.preview.clone(),
        });
        self.show(self.frame, message, size);
    }

    fn show(&self, frame: Frame, mut message: Vec<u8>, size: FrameSize) {
        let frame = u32::try_from(frame).unwrap_or(u32::MAX);
        let header = [frame, self.token, size.width(), size.height()];
        for (bytes, value) in message.as_chunks_mut::<4>().0.iter_mut().zip(header) {
            *bytes = value.to_le_bytes();
        }
        (self.sink)(Event::Picture(message));
    }

    fn advance(&mut self) {
        let Some(session) = &mut self.session else {
            return;
        };
        let step = session.step();
        if let Some(at) = session.started() {
            // เปลี่ยนค่าระหว่างเล่นทำให้เริ่มใหม่ด้วย token เดิม เวลาที่ใช้คือครั้งแรก
            let mut started = self.started.lock().unwrap_or_else(PoisonError::into_inner);
            if started.is_none_or(|(token, _)| token != self.token) {
                *started = Some((self.token, at));
            }
        }
        let problem = session.problem();
        let levels = session.levels();
        if let (Some(levels), Some(project)) = (levels, &self.project) {
            let tracks = project.tracks.iter().filter(|t| t.kind == TrackKind::Audio);
            (self.sink)(Event::Levels {
                tracks: tracks.map(|t| t.id).zip(levels.tracks).collect(),
                master: levels.master,
            });
        }
        match step {
            Ok(Step::Wait(time)) => std::thread::sleep(time),
            Ok(Step::Show(frame, message)) => {
                if let Some(size) = self.size {
                    self.show(frame, message, size);
                }
            }
            Ok(Step::Ended) => {
                self.keep_position();
                self.frame = self.project.as_ref().map_or(0, |p| p.end());
                self.stop();
            }
            Err(e) => {
                self.keep_position();
                self.stop();
                self.problem(e);
            }
        }
        if let Some(e) = problem {
            self.problem(e);
        }
    }

    fn stop(&mut self) {
        self.session = None;
        self.playing = false;
        self.report();
    }

    fn report(&self) {
        (self.sink)(Event::State {
            playing: self.playing,
            frame: self.frame,
            token: self.token,
            stats: self.stats,
        });
    }

    fn problem(&self, e: PlaybackError) {
        tracing::warn!("playback: {e}");
        (self.sink)(Event::Problem(Arc::new(e)));
    }
}

/// มีไฟล์ที่ถูกชี้ไปตำแหน่งใหม่
fn relinked(old: &Project, new: &Project) -> bool {
    let paths: HashMap<_, _> = old.media.iter().map(|m| (m.id, &m.path)).collect();
    let mut media = new.media.iter();
    media.any(|m| paths.get(&m.id).is_some_and(|path| **path != m.path))
}
