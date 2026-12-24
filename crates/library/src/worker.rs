//! thread เดียวที่อ่านโฟลเดอร์ ทำทีละชุดเล็ก ๆ เพื่อให้โฟลเดอร์ใหญ่ไม่ขวางไฟล์ใหม่ของโฟลเดอร์อื่น

use crate::{Change, Entry, Message, Shelf, Shelves, Sink, lock};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use uuid::Uuid;
use ve_core::media::MediaRef;
use ve_media::relink::{FoundFile, MAX_FILES, scan};
use ve_media::{FfmpegTools, import};
use ve_storage::database::{BinFile, Database};

/// ไฟล์ที่กำลังคัดลอกอยู่จะอ่านไม่ได้ชั่วคราว จึงยังไม่ถือว่าเสีย
pub const RETRY_FOR: Duration = Duration::from_secs(10);
const RETRY_EVERY: Duration = Duration::from_secs(2);
/// รอให้การเปลี่ยนแปลงหยุดก่อน แต่ไม่รอนานเกิน `LONGEST_WAIT`
const QUIET: Duration = Duration::from_millis(500);
const LONGEST_WAIT: Duration = Duration::from_secs(2);
const CHECK_EVERY: Duration = Duration::from_secs(3);
const PUBLISH_EVERY: Duration = Duration::from_secs(1);
const BATCH: usize = 32;

#[derive(Default)]
struct Task {
    watcher: Option<RecommendedWatcher>,
    scan_at: Option<Instant>,
    first_event: Option<Instant>,
    pending: VecDeque<FoundFile>,
    /// อ่านครบแล้วหนึ่งรอบ ไฟล์ที่พบหลังจากนี้คือไฟล์ใหม่จริง
    settled: bool,
    added: u32,
}

impl Task {
    fn scan_now() -> Self {
        Self {
            scan_at: Some(Instant::now()),
            ..Self::default()
        }
    }
}

pub struct Worker {
    database: Database,
    shelves: Shelves,
    sender: Sender<Message>,
    sink: Option<Sink>,
    tasks: HashMap<Uuid, Task>,
    next_check: Instant,
    dirty: bool,
    published: Option<Instant>,
}

/// ข้อมูลที่จำไว้จากครั้งก่อน แสดงได้ทันทีโดยไม่ต้องรออ่านไฟล์ใหม่
pub fn load(database: &Database) -> Vec<Shelf> {
    let bins = database.bins().unwrap_or_else(|e| {
        tracing::error!("cannot read smart bins: {e}");
        Vec::new()
    });
    let mut shelves = Vec::new();
    for (id, path) in bins {
        let mut shelf = Shelf::new(id, path);
        let files = database.bin_files(id).unwrap_or_else(|e| {
            tracing::warn!("cannot read remembered files: {e}");
            Vec::new()
        });
        for file in files {
            let entry = Entry {
                size: file.media.size_bytes,
                modified_ms: file.modified_ms,
                media: Some(file.media),
                failed_since: None,
            };
            shelf.files.insert(file.key, entry);
        }
        shelves.push(shelf);
    }
    shelves
}

/// Windows ไม่แยกตัวพิมพ์เล็กใหญ่
fn key(path: &Path) -> String {
    path.to_string_lossy().to_lowercase()
}

fn log(result: ve_storage::Result<()>) {
    if let Err(e) = result {
        // เสียเพียงความเร็วในการเปิดครั้งหน้า
        tracing::warn!("cannot remember smart bin: {e}");
    }
}

impl Worker {
    pub fn new(database: Database, shelves: Shelves, sender: Sender<Message>) -> Self {
        let bins = lock(&shelves);
        let tasks = bins.iter().map(|s| (s.id, Task::scan_now())).collect();
        drop(bins);
        Self {
            database,
            shelves,
            sender,
            sink: None,
            tasks,
            next_check: Instant::now(),
            dirty: false,
            published: None,
        }
    }

    pub fn run(mut self, tools: &FfmpegTools, messages: &Receiver<Message>) {
        loop {
            let first = match messages.recv_timeout(self.idle_time()) {
                Ok(message) => Some(message),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            for message in first.into_iter().chain(messages.try_iter()) {
                if self.accept(message).is_break() {
                    return;
                }
            }
            let now = Instant::now();
            if now >= self.next_check {
                self.next_check = now + CHECK_EVERY;
                self.check_folders();
            }
            for id in self.ids(|t| t.scan_at.is_some_and(|at| at <= now)) {
                self.list(id);
            }
            self.inspect_some(tools);
            self.publish();
        }
    }

    fn ids(&self, wanted: impl Fn(&Task) -> bool) -> Vec<Uuid> {
        let tasks = self.tasks.iter().filter(|(_, t)| wanted(t));
        tasks.map(|(id, _)| *id).collect()
    }

    fn idle_time(&self) -> Duration {
        if self.tasks.values().any(|t| !t.pending.is_empty()) {
            return Duration::ZERO;
        }
        let scans = self.tasks.values().filter_map(|t| t.scan_at);
        let next = scans.chain([self.next_check]).min();
        next.map_or(CHECK_EVERY, |t| t.saturating_duration_since(Instant::now()))
    }

    fn accept(&mut self, message: Message) -> ControlFlow<()> {
        let now = Instant::now();
        match message {
            Message::Stop => return ControlFlow::Break(()),
            Message::Attach(sink) => {
                self.sink = Some(sink);
                self.dirty = true;
            }
            Message::Added(id) => {
                if let Some(path) = self.path(id) {
                    log(self.database.add_bin(id, &path));
                    self.tasks.insert(id, Task::scan_now());
                }
            }
            Message::Removed(id) => {
                self.tasks.remove(&id);
                log(self.database.remove_bin(id));
                self.dirty = true;
            }
            Message::Rescan(id) => {
                if let Some(task) = self.tasks.get_mut(&id) {
                    task.scan_at = Some(now);
                }
            }
            Message::Changed(id) => {
                if let Some(task) = self.tasks.get_mut(&id) {
                    let first = *task.first_event.get_or_insert(now);
                    task.scan_at = Some((now + QUIET).min(first + LONGEST_WAIT));
                }
            }
        }
        ControlFlow::Continue(())
    }

    fn path(&self, id: Uuid) -> Option<PathBuf> {
        let shelves = lock(&self.shelves);
        shelves.iter().find(|s| s.id == id).map(|s| s.path.clone())
    }

    fn change(&mut self, id: Uuid, change: impl FnOnce(&mut Shelf)) {
        if let Some(shelf) = lock(&self.shelves).iter_mut().find(|s| s.id == id) {
            change(shelf);
            self.dirty = true;
        }
    }

    /// ไดรฟ์อาจถูกถอดหรือเสียบกลับ ซึ่ง Windows ไม่แจ้งผ่านการเฝ้าโฟลเดอร์
    fn check_folders(&mut self) {
        for id in self.ids(|_| true) {
            let Some(path) = self.path(id) else { continue };
            let there = path.is_dir();
            let watching = self.tasks.get(&id).is_some_and(|t| t.watcher.is_some());
            if there != watching
                && let Some(task) = self.tasks.get_mut(&id)
            {
                task.scan_at.get_or_insert_with(Instant::now);
            }
        }
    }

    fn watch(&self, id: Uuid, folder: &Path) -> Option<RecommendedWatcher> {
        let sender = self.sender.clone();
        let watcher = notify::recommended_watcher(move |_| {
            // รวมถึงกรณีเหตุการณ์ล้น เพราะทุกครั้งจะอ่านรายชื่อไฟล์ใหม่ทั้งโฟลเดอร์
            let _ = sender.send(Message::Changed(id));
        });
        let started = watcher.and_then(|mut w| {
            w.watch(folder, RecursiveMode::Recursive)?;
            Ok(w)
        });
        started
            .inspect_err(|e| tracing::warn!("cannot watch {}: {e}", folder.display()))
            .ok()
    }

    /// อ่านรายชื่อไฟล์ แล้วหาว่ามีอะไรเพิ่ม เปลี่ยน หรือหายไป
    fn list(&mut self, id: Uuid) {
        let Some(path) = self.path(id) else { return };
        let there = std::fs::read_dir(&path).is_ok();
        // ต้องเฝ้าก่อนอ่านรายชื่อ ไฟล์ที่มาระหว่างนั้นจึงไม่ตกหล่น
        let unwatched = self.tasks.get(&id).is_some_and(|t| t.watcher.is_none());
        let watcher = (there && unwatched).then(|| self.watch(id, &path));
        let Some(task) = self.tasks.get_mut(&id) else {
            return;
        };
        (task.scan_at, task.first_event) = (None, None);
        if !there {
            task.watcher = None;
            task.pending.clear();
            self.change(id, |s| {
                s.version += u32::from(!s.missing);
                s.missing = true;
                s.pending = 0;
            });
            return;
        }
        if let Some(watcher) = watcher {
            task.watcher = watcher;
        }
        let found = scan(&path, &AtomicBool::new(false));
        let too_many = found.len() >= MAX_FILES;
        let names: HashSet<String> = found.iter().map(|f| key(&f.path)).collect();

        let mut gone: Vec<String> = Vec::new();
        let mut pending: VecDeque<FoundFile> = VecDeque::new();
        self.change(id, |shelf| {
            let lost = shelf.files.keys().filter(|k| !names.contains(*k));
            gone = lost.cloned().collect();
            for key in &gone {
                shelf.files.remove(key);
            }
            // ไฟล์ที่อ่านไม่ได้จะลองใหม่ทุกครั้ง
            let unchanged = |f: &FoundFile| {
                shelf.files.get(&key(&f.path)).is_some_and(|e| {
                    e.media.is_some() && e.size == f.size && e.modified_ms == f.modified_ms
                })
            };
            pending = found.into_iter().filter(|f| !unchanged(f)).collect();
            shelf.version += u32::from(shelf.missing || !gone.is_empty());
            shelf.missing = false;
            shelf.too_many = too_many;
            shelf.pending = pending.len();
        });
        if !gone.is_empty() {
            log(self.database.forget_bin_files(id, &gone));
        }
        if let Some(task) = self.tasks.get_mut(&id) {
            task.settled |= pending.is_empty();
            task.pending = pending;
        }
    }

    /// อ่านหนึ่งชุดจากโฟลเดอร์ที่เหลือน้อยที่สุด
    fn inspect_some(&mut self, tools: &FfmpegTools) {
        let waiting = self.tasks.iter_mut().filter(|(_, t)| !t.pending.is_empty());
        let Some((&id, task)) = waiting.min_by_key(|(_, t)| t.pending.len()) else {
            return;
        };
        let size = BATCH.min(task.pending.len());
        let batch: Vec<FoundFile> = task.pending.drain(..size).collect();
        let left = task.pending.len();
        let settled = task.settled;
        task.settled |= left == 0;

        let paths = batch.iter().map(|f| f.path.clone()).collect();
        // น้อยกว่าตอนนำเข้า เพราะผู้ใช้อาจกำลังเล่นวิดีโออยู่
        let workers = std::thread::available_parallelism().map_or(2, |n| (n.get() / 4).clamp(1, 4));
        let cancel = AtomicBool::new(false);
        let results = import::inspect_all(tools, paths, workers, &cancel, |_| {});
        let mut remembered: Vec<BinFile> = Vec::new();
        let (mut added, mut retry) = (0, false);
        self.change(id, |shelf| {
            for (file, (_, result)) in batch.into_iter().zip(results.unwrap_or_default()) {
                let key = key(&file.path);
                let old = shelf.files.get(&key);
                let old_media = old.and_then(|e| e.media.as_ref());
                let media = match result {
                    // id เดิมทำให้รายการที่เลือกไว้บนหน้าจอไม่หลุด
                    Ok(media) => Some(MediaRef {
                        id: old_media.map_or(media.id, |m| m.id),
                        ..media
                    }),
                    Err(e) => {
                        tracing::debug!("cannot read {}: {e}", file.path.display());
                        None
                    }
                };
                let failed_since = media.is_none().then(|| {
                    let known = old.and_then(|e| e.failed_since);
                    known.unwrap_or_else(Instant::now)
                });
                retry |= failed_since.is_some_and(|t| t.elapsed() < RETRY_FOR);
                if let Some(media) = &media {
                    added += u32::from(old_media.is_none());
                    remembered.push(BinFile {
                        key: key.clone(),
                        modified_ms: file.modified_ms,
                        media: media.clone(),
                    });
                }
                let entry = Entry {
                    size: file.size,
                    modified_ms: file.modified_ms,
                    media,
                    failed_since,
                };
                shelf.files.insert(key, entry);
            }
            shelf.pending = left;
            shelf.version += u32::from(!remembered.is_empty());
        });
        log(self.database.remember_bin_files(id, &remembered));
        if let Some(task) = self.tasks.get_mut(&id) {
            if settled {
                task.added += added;
            }
            if retry {
                let at = Instant::now() + RETRY_EVERY;
                task.scan_at = Some(task.scan_at.map_or(at, |t| t.min(at)));
            }
        }
    }

    fn publish(&mut self) {
        let busy = self.tasks.values().any(|t| !t.pending.is_empty());
        let recent = self.published.is_some_and(|t| t.elapsed() < PUBLISH_EVERY);
        let Some(sink) = &self.sink else { return };
        if !self.dirty || (busy && recent) {
            return;
        }
        self.dirty = false;
        self.published = Some(Instant::now());
        let mut change = Change::default();
        for (id, task) in &mut self.tasks {
            let added = std::mem::take(&mut task.added);
            if added > 0 {
                change.added += added;
                let shelves = lock(&self.shelves);
                let shelf = shelves.iter().find(|s| s.id == *id);
                change.folder = shelf.map(|s| s.path.clone()).unwrap_or_default();
            }
        }
        sink(change);
    }
}
