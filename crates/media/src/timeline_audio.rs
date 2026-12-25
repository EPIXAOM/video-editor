//! เสียงรวมของ Timeline แบบ stereo ใช้ร่วมกันทั้ง Preview และ Export

use crate::pipe::Pipe;
use crate::{FfmpegTools, MediaError, Result, process};
use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;
use ve_audio::{Levels, Mixer};
use ve_core::audio::gain_of;
use ve_core::media::{FrameRate, MediaRef};
use ve_core::timeline::{
    Clip, ClipId, Frame, NORMAL_SPEED, Track, TrackId, TrackKind, at_normal, at_speed,
};
use ve_core::transition::Active;
use ve_core::{Project, Ticks};

pub use ve_audio::CHANNELS;
const WARM_UP_BLOCK: usize = 4096;
/// ถอดรหัสก่อนจุดเริ่มเล็กน้อย เพราะ AAC และ MP3 ต้องใช้ข้อมูลก่อนหน้า
const PREROLL_SECONDS: f64 = 0.5;

/// เสียงของไฟล์เดียว เริ่มที่ตำแหน่งที่กำหนดตรงระดับ sample
pub(crate) struct PcmStream {
    pipe: Pipe,
    bytes: Vec<u8>,
    ended: bool,
}

impl PcmStream {
    pub(crate) fn open(
        tools: &FfmpegTools,
        media: &MediaRef,
        sound: u32,
        source: Ticks,
        sample_rate: u32,
        speed: u32,
    ) -> Result<Self> {
        let path = &media.path;
        if !path.is_file() {
            return Err(MediaError::FileMissing(path.to_owned()));
        }
        let start = source.as_seconds();
        let seek = (start - PREROLL_SECONDS).max(0.0);
        let skip = start - seek;
        // ค่าปกติของ FFmpeg ลดเสียง mono ลง 3 dB เมื่อแปลงเป็น stereo
        let track = media.info.sounds().nth(sound as usize);
        let mono = track.is_some_and(|a| a.channels == 1);
        let upmix = if mono { "pan=stereo|c0=c0|c1=c0," } else { "" };
        let mut cmd = process::command(&tools.ffmpeg, ["-v", "error", "-nostdin", "-ss"]);
        cmd.arg(format!("{seek:.6}")).arg("-i").arg(path);
        // first_pts=0 เติมความเงียบเมื่อเสียงในไฟล์เริ่มช้ากว่าภาพ
        cmd.args(["-map", &format!("0:a:{sound}"), "-af"])
            .arg(format!(
                "atrim=start={skip:.6},asetpts=PTS-{skip:.6}/TB,\
             {}aresample={sample_rate}:async=1:first_pts=0,\
             {upmix}aformat=sample_fmts=flt:channel_layouts=stereo",
                tempo(speed)
            ));
        cmd.args(["-f", "f32le", "pipe:1"]);
        Ok(Self {
            pipe: Pipe::open(cmd)?,
            bytes: Vec::new(),
            ended: false,
        })
    }

    pub(crate) fn ended(&self) -> bool {
        self.ended
    }

    /// ผสมเสียงถัดไปเข้า `out` หลังจบไฟล์จะเป็นความเงียบ
    pub(crate) fn mix_into(&mut self, out: &mut [f32]) -> Result<()> {
        if self.ended {
            return Ok(());
        }
        self.bytes.resize(size_of_val(out), 0);
        let read = self.pipe.read(&mut self.bytes)?;
        self.ended = read < self.bytes.len();
        let (samples, _) = self.bytes[..read].as_chunks::<4>();
        for (o, s) in out.iter_mut().zip(samples) {
            *o += f32::from_le_bytes(*s);
        }
        Ok(())
    }
}

/// เสียงของแต่ละ track เสียงก่อนเข้า Mixer มีระดับเสียงของคลิปและ Transition แล้ว
pub struct TrackSounds {
    source: Source,
    tracks: Vec<TrackReader>,
}

struct Source {
    tools: FfmpegTools,
    project: Arc<Project>,
    sample_rate: u32,
}

struct TrackReader {
    /// เสียงถัดไปที่จะอ่าน ก่อน 0 คือความเงียบ
    position: i64,
    pieces: Vec<Piece>,
    open: Vec<Playing>,
    /// คลิปที่อ่านไม่ได้ จะเงียบจนจบคลิป
    broken: Option<ClipId>,
    /// track ที่ปิดเสียงไม่ต้องอ่าน หรืออ่านแต่ไม่ต้องแจ้งปัญหา
    audible: bool,
}

/// ช่วงที่ได้ยินคลิปหนึ่ง ยาวกว่าคลิปได้เมื่อมี Crossfade หน่วยเป็น sample
struct Piece {
    clip: Clip,
    start: i64,
    end: i64,
    fade_in: Option<(i64, i64)>,
    fade_out: Option<(i64, i64)>,
}

struct Playing {
    clip: Clip,
    stream: PcmStream,
    position: i64,
}

fn pieces(track: &Track, rate: FrameRate, sample_rate: u32) -> Vec<Piece> {
    let samples = |frame| rate.samples(frame, sample_rate);
    let span = |a: &Active| (samples(a.start), samples(a.end));
    // จุดตัดที่เสียงต่อเนื่องกันอยู่แล้วไม่ต้องผสม
    let same =
        |a: &Active| matches!((a.from, a.to), (Some(a), Some(b)) if a.continues_into(b, rate));
    let clips = track.clips.iter().enumerate();
    let pieces = clips.map(|(index, clip)| {
        let (mut start, mut end) = (samples(clip.start), samples(clip.end()));
        let coming = track.start_transition(index).filter(|a| !same(a));
        let fade_in = coming.as_ref().map(span);
        if let Some((from, _)) = fade_in {
            // ไฟล์ไม่มีเสียงก่อนจุดเริ่ม
            let before = at_normal(clip.source_in, clip.speed).0
                / (Ticks::PER_SECOND / i64::from(sample_rate));
            start = from.max(start - before);
        }
        let next = track
            .start_transition(index + 1)
            .filter(|a| a.from.is_some());
        let going = next
            .or_else(|| track.end_transition(index))
            .filter(|a| !same(a));
        let fade_out = going.as_ref().map(span);
        if let Some((_, to)) = fade_out {
            end = to;
        }
        Piece {
            clip: clip.clone(),
            start,
            end,
            fade_in,
            fade_out,
        }
    });
    pieces.collect()
}

impl TrackSounds {
    /// `starts` คือตำแหน่งเริ่มของแต่ละ track เสียงตาม [`Mixer::plan`]
    /// `every` อ่าน track ที่ปิดเสียงด้วย เพื่อเปิดเสียงระหว่างเล่นได้ทันที
    pub fn new(
        tools: FfmpegTools,
        project: Arc<Project>,
        sample_rate: u32,
        starts: &[i64],
        every: bool,
    ) -> Self {
        let rate = project.settings.frame_rate;
        let audible: Vec<TrackId> = project.audible().map(|t| t.id).collect();
        let tracks = project.tracks.iter().filter(|t| t.kind == TrackKind::Audio);
        let tracks = tracks.zip(starts).map(|(track, &position)| {
            let audible = audible.contains(&track.id);
            TrackReader {
                position,
                pieces: if audible || every {
                    pieces(track, rate, sample_rate)
                } else {
                    Vec::new()
                },
                open: Vec::new(),
                broken: None,
                audible,
            }
        });
        Self {
            tracks: tracks.collect(),
            source: Source {
                tools,
                project,
                sample_rate,
            },
        }
    }

    pub fn tracks(&self) -> usize {
        self.tracks.len()
    }

    /// เขียนเสียงถัดไปจนเต็ม `out` เสมอ track ละเท่ากันเรียงต่อกัน
    /// คลิปที่อ่านไม่ได้จะเงียบ พร้อมคืนสาเหตุครั้งเดียวต่อคลิป
    pub fn read(&mut self, out: &mut [f32]) -> Result<()> {
        out.fill(0.0);
        let size = (out.len() / self.tracks.len().max(1)).max(1);
        let mut result = Ok(());
        for (track, out) in self.tracks.iter_mut().zip(out.chunks_mut(size)) {
            let read = track.read(&self.source, out);
            if track.audible {
                result = result.and(read);
            }
        }
        result
    }
}

impl TrackReader {
    fn read(&mut self, source: &Source, out: &mut [f32]) -> Result<()> {
        let from = self.position;
        let to = from + (out.len() / CHANNELS) as i64;
        self.position = to;
        let mut result = Ok(());
        let first = self.pieces.partition_point(|p| p.end <= from);
        for piece in &self.pieces[first..] {
            let (start, end) = (piece.start.max(from), piece.end.min(to));
            if piece.start >= to {
                break;
            }
            if start >= end || self.broken == Some(piece.clip.id) {
                continue;
            }
            let mut sound = vec![0.0; (end - start) as usize * CHANNELS];
            match select(&mut self.open, source, piece, start) {
                Ok(playing) => {
                    playing.position = end;
                    let read = playing.stream.mix_into(&mut sound);
                    if read.is_err() {
                        self.broken = Some(piece.clip.id);
                        self.open.retain(|p| p.clip.id != piece.clip.id);
                    }
                    result = result.and(read);
                }
                Err(e) => {
                    self.broken = Some(piece.clip.id);
                    result = result.and(Err(e));
                }
            }
            piece.shape(source, start, &mut sound);
            let at = (start - from) as usize * CHANNELS;
            out[at..].iter_mut().zip(&sound).for_each(|(o, s)| *o += s);
        }
        // คลิปที่เพิ่งจบเก็บไว้จนอ่านครั้งถัดไป เผื่อคลิปหลังใช้ต่อ
        self.open.retain(|p| p.position >= to);
        result
    }
}

fn select<'a>(
    open: &'a mut Vec<Playing>,
    source: &Source,
    piece: &Piece,
    start: i64,
) -> Result<&'a mut Playing> {
    let rate = source.project.settings.frame_rate;
    let clip = &piece.clip;
    // คลิปที่เพิ่งตัดแบ่งใช้เสียงต่อเนื่องจากเดิมได้ รอยต่อจึงไม่มีเสียงสะดุด
    let index = open.iter().position(|p| {
        p.position == start && (p.clip.id == clip.id || p.clip.continues_into(clip, rate))
    });
    if let Some(index) = index {
        open[index].clip = clip.clone();
        return Ok(&mut open[index]);
    }
    let media = source.project.find_media(clip.media_id);
    let media = media.ok_or_else(|| MediaError::BadProbe("clip without media".into()))?;
    let skipped = start - rate.samples(clip.start, source.sample_rate);
    let skipped = Ticks(skipped * Ticks::PER_SECOND / i64::from(source.sample_rate));
    let at = Ticks((clip.source_in.0 + at_speed(skipped, clip.speed).0).max(0));
    let stream = PcmStream::open(
        &source.tools,
        media,
        clip.sound,
        at,
        source.sample_rate,
        clip.speed,
    )?;
    open.push(Playing {
        clip: clip.clone(),
        stream,
        position: start,
    });
    let last = open.len() - 1;
    Ok(&mut open[last])
}

impl Piece {
    /// ใส่ระดับเสียงของคลิปและ Fade ให้เสียงที่เริ่มที่ sample `start`
    fn shape(&self, source: &Source, start: i64, sound: &mut [f32]) {
        let volume = &self.clip.volume;
        if volume.keyframes.is_empty() {
            if volume.value != 0.0 {
                let gain = gain_of(volume.value as f32);
                sound.iter_mut().for_each(|s| *s *= gain);
            }
        } else {
            self.follow_keyframes(source, start, sound);
        }
        // sin และ cos ทำให้ความดังรวมคงที่ตลอด Crossfade
        for (fade, coming) in [(self.fade_in, true), (self.fade_out, false)] {
            let Some((a, b)) = fade else { continue };
            for (i, frame) in sound.as_chunks_mut::<CHANNELS>().0.iter_mut().enumerate() {
                let at = start + i as i64;
                if (a..b).contains(&at) {
                    let angle = ((at - a) as f64 + 0.5) / (b - a) as f64 * FRAC_PI_2;
                    let gain = if coming { angle.sin() } else { angle.cos() } as f32;
                    frame.iter_mut().for_each(|s| *s *= gain);
                }
            }
        }
    }

    /// ค่าของ Keyframe มีเฟรมละค่า ระหว่างเฟรมไล่ระดับให้ต่อเนื่อง
    fn follow_keyframes(&self, source: &Source, start: i64, sound: &mut [f32]) {
        let rate = source.project.settings.frame_rate;
        let samples = |frame| rate.samples(frame, source.sample_rate);
        let gain = |frame: Frame| gain_of(self.clip.volume.at(frame - self.clip.start) as f32);
        let per_second = i128::from(source.sample_rate) * i128::from(rate.den);
        let mut frame = (i128::from(start) * i128::from(rate.num) / per_second) as Frame;
        let (mut from, mut to) = (samples(frame), samples(frame + 1));
        let (mut a, mut b) = (gain(frame), gain(frame + 1));
        for (i, pair) in sound.as_chunks_mut::<CHANNELS>().0.iter_mut().enumerate() {
            let at = start + i as i64;
            while at >= to {
                frame += 1;
                (from, to) = (to, samples(frame + 1));
                (a, b) = (b, gain(frame + 1));
            }
            let by = a + (b - a) * ((at - from) as f32 / (to - from) as f32);
            pair.iter_mut().for_each(|s| *s *= by);
        }
    }
}

/// เสียงรวมที่ผ่าน Filter และ Mixer แล้ว
pub struct TimelineAudio {
    tracks: TrackSounds,
    mixer: Mixer,
    /// เสียงช่วงแรกที่ต้องประมวลผลแล้วทิ้ง
    discard: usize,
    raw: Vec<f32>,
    levels: Levels,
}

impl TimelineAudio {
    pub fn new(tools: FfmpegTools, project: Arc<Project>, sample_rate: u32, from: Frame) -> Self {
        let mixer = Mixer::new(&project, sample_rate);
        let plan = mixer.plan(project.settings.frame_rate.samples(from, sample_rate));
        Self {
            tracks: TrackSounds::new(tools, project, sample_rate, &plan.starts, false),
            mixer,
            discard: plan.discard,
            raw: Vec::new(),
            levels: Levels::default(),
        }
    }

    /// เขียนเสียงถัดไปจนเต็ม `out` เสมอ คลิปที่อ่านไม่ได้จะเงียบ พร้อมคืนสาเหตุครั้งเดียวต่อคลิป
    pub fn read(&mut self, out: &mut [f32]) -> Result<()> {
        let mut result = Ok(());
        while self.discard > 0 {
            let size = self.discard.min(WARM_UP_BLOCK);
            let mut unused = vec![0.0; size * CHANNELS];
            result = result.and(self.next(&mut unused));
            self.discard -= size;
        }
        let read = self.next(out);
        result.and(read)
    }

    fn next(&mut self, out: &mut [f32]) -> Result<()> {
        self.raw.resize(out.len() * self.tracks.tracks(), 0.0);
        let result = self.tracks.read(&mut self.raw);
        self.mixer.process(&mut self.raw, out, &mut self.levels);
        result
    }
}

/// `atempo` เปลี่ยนความเร็วโดยเสียงไม่สูงหรือต่ำลง แต่ละตัวรับค่า 0.5 ถึง 2 จึงต่อกันหลายตัว
fn tempo(speed: u32) -> String {
    if speed == NORMAL_SPEED {
        return String::new();
    }
    let mut left = f64::from(speed) / f64::from(NORMAL_SPEED);
    let mut chain = String::new();
    while left > 2.0 {
        chain.push_str("atempo=2,");
        left /= 2.0;
    }
    while left < 0.5 {
        chain.push_str("atempo=0.5,");
        left /= 0.5;
    }
    chain.push_str(&format!("atempo={left:.6},"));
    chain
}
