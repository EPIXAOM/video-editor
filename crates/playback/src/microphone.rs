//! อัดเสียงจากไมค์ และหาว่าเสียงช่วงใดตรงกับจุดที่ Timeline เริ่มเล่น

use crate::PlaybackError;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, Stream};
use rtrb::{Consumer, Producer, RingBuffer};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// เสียงที่รอเขียนลงดิสก์ เผื่อดิสก์ช้าเป็นช่วง ๆ
const BUFFER_SECONDS: usize = 5;
/// เก็บไม่เกินสองช่องแรกของอุปกรณ์
const CHANNELS: usize = 2;
const POLL: Duration = Duration::from_millis(10);
/// กันลืมปิด ไฟล์ WAV จำกัดที่ 4 GB
pub const MAX_SECONDS: u64 = 4 * 3600;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Microphone {
    /// ใช้เปิดอุปกรณ์เดิมในครั้งถัดไป
    pub id: String,
    pub name: String,
}

/// เสียงชุดหนึ่ง sample แรกถูกเก็บที่เวลา `at`
#[derive(Clone, Copy)]
struct Anchor {
    at: Instant,
    first: u64,
}

#[derive(Default)]
struct Flags {
    stop: AtomicBool,
    lost: AtomicBool,
    /// จำนวนเฟรมเสียงที่ทิ้งเพราะเขียนไม่ทัน
    dropped: AtomicU64,
}

/// ปลายทางของเสียงจากไมค์ ห้ามจองหน่วยความจำ ล็อก หรืออ่านเขียนไฟล์
struct Capture {
    samples: Producer<f32>,
    anchors: Producer<Anchor>,
    channels: usize,
    captured: u64,
    flags: Arc<Flags>,
}

impl Capture {
    fn receive(&mut self, data: &[f32], at: Instant) {
        let frames = data.len() / self.channels;
        // เต็มแปลว่ามีของเก่าที่ใช้คำนวณเวลาได้รออยู่แล้ว
        let _ = self.anchors.push(Anchor {
            at,
            first: self.captured,
        });
        let count = frames.min(self.samples.slots() / CHANNELS);
        for frame in data.chunks_exact(self.channels).take(count) {
            let left = frame[0];
            let right = frame.get(1).copied().unwrap_or(left);
            let _ = self.samples.push(left);
            let _ = self.samples.push(right);
        }
        self.captured += count as u64;
        if count < frames {
            let dropped = (frames - count) as u64;
            self.flags.dropped.fetch_add(dropped, Ordering::Relaxed);
        }
    }
}

/// การอัดหนึ่งครั้ง
struct Take {
    file: BufWriter<File>,
    path: PathBuf,
    /// เวลาที่เฟรมแรกของไฟล์ถูกเก็บ
    began: Option<Instant>,
    frames: u64,
    peaks: [f32; CHANNELS],
    problem: Option<std::io::Error>,
}

#[derive(Default)]
struct Shared {
    take: Mutex<Option<Take>>,
    /// ยอดคลื่นตั้งแต่ครั้งก่อนที่อ่าน
    level: Mutex<f32>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// เสียงที่อัดเสร็จ ยังไม่ผ่าน Filter
#[derive(Debug)]
pub struct Recording {
    raw: PathBuf,
    pub sample_rate: u32,
    pub frames: u64,
    /// เวลาที่เฟรมแรกถูกเก็บ
    pub began: Instant,
    pub dropped: u64,
    /// น้ำหนักของสองช่องเมื่อรวมเป็นเสียงเดียว
    mix: [f32; CHANNELS],
}

enum Source {
    Device {
        _stream: Stream,
    },
    /// เสียงสังเคราะห์สำหรับ test มีเฉพาะ debug build
    Tone,
}

/// ไมค์ที่เปิดอยู่ ปิดเมื่อถูกทิ้ง
pub struct Mic {
    _source: Source,
    sample_rate: u32,
    shared: Arc<Shared>,
    flags: Arc<Flags>,
}

fn device_error(e: impl std::fmt::Display) -> PlaybackError {
    PlaybackError::Microphone(e.to_string())
}

fn open_error(e: &cpal::Error) -> PlaybackError {
    match e.kind() {
        ErrorKind::PermissionDenied => PlaybackError::MicrophoneDenied(e.to_string()),
        _ => device_error(e),
    }
}

/// ไมค์ทั้งหมดของเครื่อง ตัวเริ่มต้นของ Windows อยู่แรก
pub fn microphones() -> Result<Vec<Microphone>, PlaybackError> {
    let host = cpal::default_host();
    let describe = |d: &cpal::Device| {
        let id = d.id().ok()?.to_string();
        let name = d.description().ok()?.name().to_owned();
        Some(Microphone { id, name })
    };
    let first = host.default_input_device().as_ref().and_then(describe);
    let devices = host.input_devices().map_err(device_error)?;
    let mut all: Vec<Microphone> = first.into_iter().collect();
    for device in devices.filter_map(|d| describe(&d)) {
        if !all.iter().any(|m| m.id == device.id) {
            all.push(device);
        }
    }
    Ok(all)
}

impl Mic {
    /// `id` จาก `microphones` ถ้าไม่ระบุใช้ตัวเริ่มต้นของ Windows
    pub fn open(id: Option<&str>) -> Result<Self, PlaybackError> {
        let host = cpal::default_host();
        let device = match id {
            Some(id) => {
                let mut devices = host.input_devices().map_err(device_error)?;
                devices.find(|d| d.id().is_ok_and(|found| found.to_string() == id))
            }
            None => host.default_input_device(),
        };
        let device = device.ok_or(PlaybackError::NoMicrophone)?;
        let supported = device.default_input_config().map_err(|e| open_error(&e))?;
        let config: cpal::StreamConfig = supported.config();
        let sample_rate = config.sample_rate;
        let (mut capture, work) = Self::parts(sample_rate, usize::from(config.channels));
        let flags = work.flags.clone();
        let state = flags.clone();
        let stream = device
            .build_input_stream(
                config,
                move |data: &[f32], info: &cpal::InputCallbackInfo| {
                    let time = info.timestamp();
                    let age = time.callback.checked_duration_since(time.capture);
                    let now = Instant::now();
                    let at = now.checked_sub(age.unwrap_or_default());
                    capture.receive(data, at.unwrap_or(now));
                },
                move |e: cpal::Error| {
                    tracing::warn!("microphone: {e}");
                    if matches!(
                        e.kind(),
                        ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated
                    ) {
                        state.lost.store(true, Ordering::Release);
                    }
                },
                Some(Duration::from_secs(3)),
            )
            .map_err(|e| open_error(&e))?;
        stream.play().map_err(|e| open_error(&e))?;
        Ok(Self::running(
            Source::Device { _stream: stream },
            sample_rate,
            flags,
            work,
        ))
    }

    /// ไมค์จำลองที่ได้ยินเสียงความถี่เดียวตลอด ใช้ใน test
    pub fn tone(frequency: f32) -> Self {
        const RATE: u32 = 48_000;
        const BLOCK: u32 = RATE / 100;
        let (mut capture, work) = Self::parts(RATE, 1);
        let flags = work.flags.clone();
        let state = flags.clone();
        std::thread::spawn(move || {
            let began = Instant::now();
            let step = std::f32::consts::TAU * frequency / RATE as f32;
            for block in 0_u32.. {
                if state.stop.load(Ordering::Acquire) {
                    return;
                }
                let first = block * BLOCK;
                let at = began + Duration::from_millis(u64::from(block) * 10);
                let ready = at + Duration::from_millis(10);
                std::thread::sleep(ready.saturating_duration_since(Instant::now()));
                let wave = |i| ((first + i) as f32 * step).sin() * 0.5;
                let data: Vec<f32> = (0..BLOCK).map(wave).collect();
                capture.receive(&data, at);
            }
        });
        Self::running(Source::Tone, RATE, flags, work)
    }

    fn parts(sample_rate: u32, channels: usize) -> (Capture, Work) {
        let flags = Arc::new(Flags::default());
        let (samples, pending) = RingBuffer::new(sample_rate as usize * CHANNELS * BUFFER_SECONDS);
        let (anchors, times) = RingBuffer::new(1024);
        let capture = Capture {
            samples,
            anchors,
            channels: channels.max(1),
            captured: 0,
            flags: flags.clone(),
        };
        let work = Work {
            samples: pending,
            anchors: times,
            read: 0,
            time: None,
            sample_rate,
            shared: Arc::default(),
            flags,
        };
        (capture, work)
    }

    fn running(source: Source, sample_rate: u32, flags: Arc<Flags>, work: Work) -> Self {
        let shared = work.shared.clone();
        std::thread::spawn(move || work.run());
        Self {
            _source: source,
            sample_rate,
            shared,
            flags,
        }
    }

    /// ยอดคลื่นตั้งแต่ครั้งก่อนที่ถาม 1.0 คือเต็มที่
    pub fn level(&self) -> f32 {
        std::mem::take(&mut *lock(&self.shared.level))
    }

    /// ถูกถอดหรือปิดไปแล้ว
    pub fn is_lost(&self) -> bool {
        self.flags.lost.load(Ordering::Acquire)
    }

    pub fn is_recording(&self) -> bool {
        lock(&self.shared.take).is_some()
    }

    /// เริ่มเก็บเสียงลงไฟล์ชั่วคราว `raw` ถ้ากำลังอัดอยู่จะทิ้งของเดิม
    pub fn start(&self, raw: &Path) -> std::io::Result<()> {
        let file = BufWriter::new(File::create(raw)?);
        self.flags.dropped.store(0, Ordering::Relaxed);
        *lock(&self.shared.take) = Some(Take {
            file,
            path: raw.to_owned(),
            began: None,
            frames: 0,
            peaks: [0.0; CHANNELS],
            problem: None,
        });
        Ok(())
    }

    /// จบการอัด None คือไม่ได้อัดอยู่ หรือยังไม่มีเสียงเข้ามาเลย
    pub fn stop(&self) -> std::io::Result<Option<Recording>> {
        // เสียงช่วงสุดท้ายยังอยู่ระหว่างทาง
        std::thread::sleep(POLL * 4);
        let Some(mut take) = lock(&self.shared.take).take() else {
            return Ok(None);
        };
        if let Some(problem) = take.problem {
            return Err(problem);
        }
        take.file.flush()?;
        let Some(began) = take.began else {
            return Ok(None);
        };
        // บางอุปกรณ์มีเสียงช่องเดียวจากสอง รวมครึ่งต่อครึ่งแล้วเสียงจะเบาลงครึ่งหนึ่ง
        let [left, right] = take.peaks;
        let mix = if right < left * 0.02 {
            [1.0, 0.0]
        } else if left < right * 0.02 {
            [0.0, 1.0]
        } else {
            [0.5, 0.5]
        };
        Ok(Some(Recording {
            raw: take.path,
            sample_rate: self.sample_rate,
            frames: take.frames,
            began,
            dropped: self.flags.dropped.load(Ordering::Relaxed),
            mix,
        }))
    }
}

impl Drop for Mic {
    fn drop(&mut self) {
        self.flags.stop.store(true, Ordering::Release);
    }
}

/// thread ที่รับเสียงจากไมค์มาวัดระดับและเขียนไฟล์
struct Work {
    samples: Consumer<f32>,
    anchors: Consumer<Anchor>,
    /// จำนวนเฟรมที่อ่านไปแล้ว
    read: u64,
    time: Option<Anchor>,
    sample_rate: u32,
    shared: Arc<Shared>,
    flags: Arc<Flags>,
}

impl Work {
    fn run(mut self) {
        let mut block = Vec::new();
        let limit = MAX_SECONDS * u64::from(self.sample_rate);
        while !self.flags.stop.load(Ordering::Acquire) {
            std::thread::sleep(POLL);
            self.step(&mut block, limit);
        }
    }

    /// เวลาที่เฟรมถัดไปซึ่งยังไม่ได้อ่านถูกเก็บ
    fn next_time(&mut self) -> Option<Instant> {
        while let Ok(anchor) = self.anchors.peek() {
            if self.time.is_some() && anchor.first > self.read {
                break;
            }
            self.time = Some(*anchor);
            let _ = self.anchors.pop();
        }
        let anchor = self.time?;
        let after = self.read.saturating_sub(anchor.first);
        let seconds = after as f64 / f64::from(self.sample_rate);
        Some(anchor.at + Duration::from_secs_f64(seconds))
    }

    fn step(&mut self, block: &mut Vec<f32>, limit: u64) {
        let count = self.samples.slots() / CHANNELS;
        if count == 0 {
            return;
        }
        let at = self.next_time();
        block.clear();
        block.extend((0..count * CHANNELS).map(|_| self.samples.pop().unwrap_or(0.0)));
        self.read += count as u64;
        let peak = block.iter().fold(0.0_f32, |max, s| max.max(s.abs()));
        {
            let mut level = lock(&self.shared.level);
            *level = level.max(peak);
        }
        let mut take = lock(&self.shared.take);
        let Some(take) = take.as_mut() else { return };
        if take.problem.is_some() || take.frames >= limit {
            return;
        }
        take.began = take.began.or(at);
        take.frames += count as u64;
        for frame in block.as_chunks::<CHANNELS>().0 {
            for (peak, sample) in take.peaks.iter_mut().zip(frame) {
                *peak = peak.max(sample.abs());
            }
        }
        let bytes: Vec<u8> = block.iter().flat_map(|s| s.to_le_bytes()).collect();
        take.problem = take.file.write_all(&bytes).err();
    }
}

impl Recording {
    /// วินาทีในไฟล์ที่ตรงกับเวลา `at` ไม่เกินความยาวของไฟล์
    pub fn seconds_at(&self, at: Instant, delay: Duration) -> f64 {
        // ไมค์ที่ส่งเสียงช้ากว่าจริง เสียงที่พูดตอน `at` จึงอยู่ช้าไปในไฟล์
        let after = at.saturating_duration_since(self.began) + delay;
        after.as_secs_f64().min(self.seconds())
    }

    pub fn seconds(&self) -> f64 {
        self.frames as f64 / f64::from(self.sample_rate)
    }

    fn blocks(
        &self,
        mut use_block: impl FnMut(&[f32]) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        let mut file = BufReader::new(File::open(&self.raw)?);
        let mut left = self.frames;
        let mut bytes = Vec::new();
        while left > 0 {
            let count = left.min(16_384);
            bytes.resize(count as usize * CHANNELS * 4, 0);
            file.read_exact(&mut bytes)?;
            let mut values = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b));
            let mono: Vec<f32> = std::iter::from_fn(|| Some([values.next()?, values.next()?]))
                .map(|[l, r]| l * self.mix[0] + r * self.mix[1])
                .collect();
            use_block(&mono)?;
            left -= count;
        }
        Ok(())
    }

    #[cfg(test)]
    fn samples(&self) -> std::io::Result<Vec<f32>> {
        let mut all = Vec::with_capacity(self.frames as usize);
        self.blocks(|block| {
            all.extend_from_slice(block);
            Ok(())
        })?;
        Ok(all)
    }

    /// เขียนเป็น WAV mono 24-bit ไฟล์ปลายทางปรากฏเมื่อเขียนครบแล้วเท่านั้น
    pub fn save(&self, output: &Path) -> std::io::Result<()> {
        let mut part = output.as_os_str().to_owned();
        part.push(".part");
        let part = PathBuf::from(part);
        let result = self.write_wav(&part);
        let result = result.and_then(|()| std::fs::rename(&part, output));
        if result.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        result
    }

    fn write_wav(&self, path: &Path) -> std::io::Result<()> {
        let mut file = BufWriter::new(File::create(path)?);
        file.write_all(&wav_header(self.sample_rate, self.frames))?;
        self.blocks(|block| {
            for sample in block {
                let value = (sample.clamp(-1.0, 1.0) * 8_388_607.0).round() as i32;
                file.write_all(&value.to_le_bytes()[..3])?;
            }
            Ok(())
        })?;
        if self.frames % 2 == 1 {
            file.write_all(&[0])?;
        }
        file.into_inner().map_err(std::io::Error::other)?.sync_all()
    }
}

/// หัวไฟล์ของ PCM mono 24-bit
fn wav_header(sample_rate: u32, frames: u64) -> Vec<u8> {
    let data = u32::try_from(frames * 3).unwrap_or(u32::MAX - 64);
    let mut out = Vec::with_capacity(44);
    out.extend(b"RIFF");
    out.extend((36 + data + data % 2).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    out.extend(1_u16.to_le_bytes());
    out.extend(1_u16.to_le_bytes());
    out.extend(sample_rate.to_le_bytes());
    out.extend((sample_rate * 3).to_le_bytes());
    out.extend(3_u16.to_le_bytes());
    out.extend(24_u16.to_le_bytes());
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn temporary(name: &str) -> PathBuf {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/voice-tests");
        std::fs::create_dir_all(&folder).unwrap();
        folder.join(name)
    }

    /// ป้อนเสียงที่รู้เวลาเก็บแน่นอน แล้วหาตำแหน่งในไฟล์ของเวลาที่ Timeline เริ่มเล่น
    #[test]
    fn the_file_position_follows_the_clock() {
        let (mut capture, mut work) = Mic::parts(48_000, 1);
        let shared = work.shared.clone();
        let begin = Instant::now();
        let mut block = Vec::new();
        let feed = |capture: &mut Capture, number: u64| {
            let value = |i: u64| (number * 480 + i) as f32 / 1e6;
            let data: Vec<f32> = (0..480).map(value).collect();
            capture.receive(&data, begin + Duration::from_millis(number * 10));
        };
        // หนึ่งวินาทีแรกยังไม่ได้อัด
        for n in 0..100 {
            feed(&mut capture, n);
            work.step(&mut block, u64::MAX);
        }
        let mic = Mic {
            _source: Source::Tone,
            sample_rate: 48_000,
            shared,
            flags: Arc::default(),
        };
        mic.start(&temporary("clock.f32")).unwrap();
        for n in 100..200 {
            feed(&mut capture, n);
            // thread อ่านไม่ตรงกับจังหวะของไมค์
            if n % 7 == 0 || n == 199 {
                work.step(&mut block, u64::MAX);
            }
        }
        let recording = mic.stop().unwrap().unwrap();
        assert_eq!(recording.frames, 48_000);
        let at = begin + Duration::from_millis(1250);
        let seconds = recording.seconds_at(at, Duration::ZERO);
        assert!((seconds - 0.25).abs() < 1e-4, "{seconds}");
        let late = recording.seconds_at(at, Duration::from_millis(40));
        assert!((late - 0.29).abs() < 1e-4, "{late}");
        // sample ตรงตำแหน่งนั้นคือเสียงที่เก็บ ณ เวลานั้นจริง
        let samples = recording.samples().unwrap();
        let found = samples[(seconds * 48_000.0).round() as usize] * 1e6;
        assert!((found - 60_000.0).abs() < 8.0, "{found}");
        assert_eq!(recording.seconds_at(begin, Duration::ZERO), 0.0);
    }

    #[test]
    fn one_sided_microphones_keep_their_loudness_and_files_are_valid() {
        let (mut capture, mut work) = Mic::parts(44_100, 2);
        let mic = Mic {
            _source: Source::Tone,
            sample_rate: 44_100,
            shared: work.shared.clone(),
            flags: Arc::default(),
        };
        mic.start(&temporary("side.f32")).unwrap();
        let data: Vec<f32> = (0..101).flat_map(|_| [0.5, 0.0]).collect();
        capture.receive(&data, Instant::now());
        work.step(&mut Vec::new(), u64::MAX);
        assert!((mic.level() - 0.5).abs() < 1e-6 && mic.level() == 0.0);
        let recording = mic.stop().unwrap().unwrap();
        assert!(recording.samples().unwrap().iter().all(|s| *s == 0.5));
        let wav = temporary("side.wav");
        recording.save(&wav).unwrap();
        let bytes = std::fs::read(&wav).unwrap();
        assert_eq!(bytes.len(), 44 + 303 + 1);
        assert_eq!(&bytes[40..44], 303_u32.to_le_bytes());
        assert_eq!(&bytes[4..8], ((bytes.len() - 8) as u32).to_le_bytes());
        assert!(mic.stop().unwrap().is_none());
    }

    #[test]
    fn sound_that_cannot_be_written_in_time_is_counted() {
        let (mut capture, mut work) = Mic::parts(1000, 1);
        let mic = Mic {
            _source: Source::Tone,
            sample_rate: 1000,
            shared: work.shared.clone(),
            flags: work.flags.clone(),
        };
        mic.start(&temporary("full.f32")).unwrap();
        capture.receive(&vec![0.1; 5600], Instant::now());
        work.step(&mut Vec::new(), u64::MAX);
        let recording = mic.stop().unwrap().unwrap();
        assert_eq!((recording.frames, recording.dropped), (5000, 600));
    }

    #[test]
    fn the_test_tone_runs_in_real_time() {
        let mic = Mic::tone(440.0);
        std::thread::sleep(Duration::from_millis(100));
        mic.start(&temporary("tone.f32")).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let recording = mic.stop().unwrap().unwrap();
        assert!((0.4..0.8).contains(&recording.seconds()), "{recording:?}");
        assert!(mic.level() > 0.4);
    }

    /// เปิดไมค์จริงแล้วนับจำนวนเสียงที่เข้ามา ไม่เก็บและไม่ดูเนื้อเสียง
    #[test]
    #[ignore = "opens the real microphone"]
    fn the_real_microphone_delivers_sound_in_time() {
        println!("{:?}", microphones().unwrap());
        let mic = Mic::open(None).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let raw = temporary("real.f32");
        mic.start(&raw).unwrap();
        let started = Instant::now();
        std::thread::sleep(Duration::from_secs(1));
        let recording = mic.stop().unwrap();
        std::fs::remove_file(&raw).unwrap();
        let recording = recording.unwrap();
        let late = recording.began.saturating_duration_since(started);
        println!(
            "{} Hz, {:.3} s, began {late:?} after start, {} dropped",
            recording.sample_rate,
            recording.seconds(),
            recording.dropped
        );
        assert!((0.8..1.3).contains(&recording.seconds()));
    }
}
