//! สำเนาขนาดเล็กของวิดีโอ ใช้กับ Preview เท่านั้น Export ใช้ไฟล์ต้นฉบับเสมอ

use crate::cache::{self, Cache};
use crate::pipe::Pipe;
use crate::{FfmpegTools, MediaError, Result, process};
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use ts_rs::TS;
use ve_core::media::{MediaKind, MediaRef};

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const BYTES_PER_SECOND: u64 = 1_000_000;
/// keyframe ห่างกันไม่เกินเท่านี้เฟรม จึงเลื่อนหาตำแหน่งได้เร็ว
const GOP: &str = "15";
/// ไม่ทำให้ดิสก์เต็มเพราะไฟล์ที่ผู้ใช้ไม่ได้สั่งบันทึก
const SPARE_BYTES: u64 = 2_000_000_000;

fn pixels(media: &MediaRef) -> u64 {
    match &media.info.video {
        Some(v) if media.info.kind == MediaKind::Video => u64::from(v.width) * u64::from(v.height),
        _ => 0,
    }
}

/// วิดีโอที่เล็กอยู่แล้วไม่ได้ประโยชน์จาก Proxy
pub fn is_useful(media: &MediaRef) -> bool {
    pixels(media) > u64::from(WIDTH * HEIGHT)
}

/// ใหญ่กว่า Full HD มากพอที่ควรสร้างให้โดยไม่ต้องสั่ง
pub fn is_recommended(media: &MediaRef) -> bool {
    pixels(media) > 1920 * 1200
}

fn file(dir: &Path, media: &MediaRef) -> PathBuf {
    dir.join(format!("{}-{HEIGHT}.mov", media.fingerprint))
}

/// ไฟล์ที่ Preview ควรอ่าน ถ้าต้นฉบับหายจะคืนต้นฉบับ เพื่อให้ผู้ใช้รู้ก่อนถึงตอนส่งออก
pub fn playable(dir: Option<&Path>, media: &MediaRef) -> PathBuf {
    let proxy = dir.filter(|_| is_useful(media)).map(|d| file(d, media));
    match proxy {
        Some(proxy) if proxy.is_file() && media.path.is_file() => {
            cache::touch(&proxy);
            proxy
        }
        _ => media.path.clone(),
    }
}

/// คืน None เมื่อถูกยกเลิก
pub fn create(
    tools: &FfmpegTools,
    media: &MediaRef,
    dir: &Path,
    cancel: &AtomicBool,
    on_percent: impl Fn(u32),
) -> Result<Option<PathBuf>> {
    let target = file(dir, media);
    if target.is_file() {
        return Ok(Some(target));
    }
    if !media.path.is_file() {
        return Err(MediaError::FileMissing(media.path.clone()));
    }
    std::fs::create_dir_all(dir)?;
    let seconds = media.info.duration.map_or(0.0, |d| d.as_seconds());
    let needed = (seconds * BYTES_PER_SECOND as f64) as u64 + SPARE_BYTES;
    if cache::free_space(dir).is_some_and(|free| free < needed) {
        return Err(std::io::Error::from(ErrorKind::StorageFull).into());
    }
    let partial = cache::partial(&target);
    let result = encode(tools, &media.path, &partial, cancel, |done| {
        on_percent((done / seconds.max(0.001) * 100.0).clamp(0.0, 99.0) as u32);
    });
    match result {
        Ok(true) => {
            std::fs::rename(&partial, &target)?;
            Ok(Some(target))
        }
        other => {
            let _ = std::fs::remove_file(&partial);
            other.map(|_| None)
        }
    }
}

fn encode(
    tools: &FfmpegTools,
    source: &Path,
    output: &Path,
    cancel: &AtomicBool,
    on_seconds: impl Fn(f64),
) -> Result<bool> {
    let args = ["-v", "error", "-nostdin", "-y", "-i"];
    let mut cmd = process::background_command(&tools.ffmpeg, args);
    cmd.arg(source).args(["-map", "0:v:0", "-vf"]);
    // เวลาของทุกเฟรมต้องเท่าต้นฉบับ ยกเว้นเฟรมแรกที่ต้องเริ่มที่ 0
    // ไม่อย่างนั้นไฟล์ที่ภาพเริ่มช้ากว่าเสียงจะเลื่อนเมื่อไม่มีเสียงแล้ว
    cmd.arg(format!(
        "setpts='if(eq(N,0),0,PTS)',scale=trunc(iw*sar/2)*2:ih,\
         scale={WIDTH}:{HEIGHT}:force_original_aspect_ratio=decrease:force_divisible_by=2:\
         out_color_matrix=bt709:out_range=limited,setsar=1,format=yuv420p"
    ));
    cmd.args(["-fps_mode", "passthrough", "-enc_time_base", "demux"]);
    cmd.args(["-c:v", "libopenh264", "-b:v", "8M", "-g", GOP]);
    cmd.args(["-colorspace", "bt709", "-color_range", "tv"]);
    cmd.args(["-progress", "pipe:1", "-stats_period", "0.25"]);
    cmd.arg(output);
    let mut progress = Pipe::open(cmd)?;
    let mut text = Vec::new();
    let mut chunk = [0; 4096];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let read = progress.read_some(&mut chunk)?;
        if read == 0 {
            return Ok(true);
        }
        text.extend_from_slice(&chunk[..read]);
        while let Some(end) = text.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = text.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let time = line.trim().strip_prefix("out_time_us=");
            if let Some(us) = time.and_then(|t| t.parse::<f64>().ok()) {
                on_seconds(us / 1e6);
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct ProxyStatus {
    /// fingerprint ของวิดีโอที่มี Proxy แล้ว
    pub ready: Vec<String>,
    pub waiting: u32,
    pub current: Option<ProxyJob>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct ProxyJob {
    #[ts(type = "string")]
    pub path: PathBuf,
    pub percent: u32,
}

pub enum ProxyEvent {
    Status(ProxyStatus),
    Failed(Arc<MediaError>),
}

pub type ProxySink = Box<dyn Fn(ProxyEvent) + Send>;

#[derive(Default)]
struct Queue {
    waiting: VecDeque<MediaRef>,
    current: Option<ProxyJob>,
    cancel: Arc<AtomicBool>,
    ready: Vec<String>,
    /// เคยเข้าคิวแล้ว ไม่สร้างให้เองซ้ำหลังผู้ใช้ยกเลิก สร้างไม่สำเร็จ หรือถูกลบเพราะ cache เต็ม
    seen: HashSet<String>,
    sink: Option<ProxySink>,
}

struct Shared {
    cache: Arc<Cache>,
    queue: Mutex<Queue>,
    wake: Condvar,
}

/// สร้าง Proxy ทีละไฟล์เบื้องหลัง
#[derive(Clone)]
pub struct Proxies(Arc<Shared>);

impl Proxies {
    /// `tools` เป็น None เมื่อไม่พบ FFmpeg งานจะค้างในคิวโดยไม่ทำอะไร
    pub fn start(tools: Option<FfmpegTools>, cache: Arc<Cache>) -> Self {
        cache::remove_partials(&cache.proxies);
        let this = Self(Arc::new(Shared {
            cache,
            queue: Mutex::default(),
            wake: Condvar::new(),
        }));
        this.refresh();
        if let Some(tools) = tools {
            let worker = this.clone();
            std::thread::spawn(move || worker.run(&tools));
        }
        this
    }

    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.0.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn attach(&self, sink: ProxySink) {
        let mut queue = self.lock();
        queue.sink = Some(sink);
        queue.report();
    }

    /// อ่านรายชื่อที่มีอยู่ใหม่ หลัง cache ถูกลบ
    pub fn refresh(&self) {
        let files = std::fs::read_dir(&self.0.cache.proxies);
        let names = files.into_iter().flatten().flatten().map(|f| f.file_name());
        let suffix = format!("-{HEIGHT}.mov");
        let ready = names
            .filter_map(|n| Some(n.to_str()?.strip_suffix(&suffix)?.to_owned()))
            .collect();
        let mut queue = self.lock();
        queue.ready = ready;
        queue.report();
    }

    /// ผู้ใช้สั่งเอง คืนจำนวนที่เข้าคิว
    pub fn request(&self, media: &[MediaRef]) -> usize {
        self.add(media, true)
    }

    /// เลือกเฉพาะไฟล์ใหญ่ และไม่ซ้ำกับที่เคยทำหรือยกเลิกไปแล้ว
    pub fn suggest(&self, media: &[MediaRef]) {
        self.add(media, false);
    }

    fn add(&self, media: &[MediaRef], asked: bool) -> usize {
        let mut queue = self.lock();
        let mut added = 0;
        for item in media {
            let wanted = if asked {
                is_useful(item)
            } else {
                is_recommended(item) && !queue.seen.contains(&item.fingerprint)
            };
            let same = |m: &MediaRef| m.fingerprint == item.fingerprint;
            let running = queue.current.as_ref().is_some_and(|c| c.path == item.path);
            if !wanted
                || running
                || queue.ready.contains(&item.fingerprint)
                || queue.waiting.iter().any(same)
            {
                continue;
            }
            queue.seen.insert(item.fingerprint.clone());
            queue.waiting.push_back(item.clone());
            added += 1;
        }
        if added > 0 {
            queue.report();
            self.0.wake.notify_one();
        }
        added
    }

    /// หยุดงานปัจจุบันและล้างคิว
    pub fn cancel(&self) {
        let mut queue = self.lock();
        queue.waiting.clear();
        queue.cancel.store(true, Ordering::Relaxed);
        queue.report();
    }

    fn run(&self, tools: &FfmpegTools) {
        loop {
            let (media, cancel) = {
                let mut queue = self.lock();
                loop {
                    if let Some(media) = queue.waiting.pop_front() {
                        queue.cancel = Arc::default();
                        queue.current = Some(ProxyJob {
                            path: media.path.clone(),
                            percent: 0,
                        });
                        queue.report();
                        break (media, queue.cancel.clone());
                    }
                    queue = self
                        .0
                        .wake
                        .wait(queue)
                        .unwrap_or_else(PoisonError::into_inner);
                }
            };
            let cache = &self.0.cache;
            let result = create(tools, &media, &cache.proxies, &cancel, |percent| {
                let mut queue = self.lock();
                if let Some(job) = &mut queue.current
                    && job.percent != percent
                {
                    job.percent = percent;
                    queue.report();
                }
            });
            if let Ok(Some(made)) = &result {
                cache.trim(Some(made));
            }
            self.lock().current = None;
            self.refresh();
            if let Err(e) = result {
                tracing::warn!("cannot create a proxy: {e}");
                if let Some(sink) = &self.lock().sink {
                    sink(ProxyEvent::Failed(Arc::new(e)));
                }
            }
        }
    }
}

impl Queue {
    fn report(&self) {
        if let Some(sink) = &self.sink {
            sink(ProxyEvent::Status(ProxyStatus {
                ready: self.ready.clone(),
                waiting: u32::try_from(self.waiting.len()).unwrap_or(u32::MAX),
                current: self.current.clone(),
            }));
        }
    }
}
