//! Smart Bin: โฟลเดอร์ที่โปรแกรมเฝ้าดูและแสดงไฟล์สื่อข้างในให้เสมอ
//! ใช้ได้กับทุก Project และไม่คัดลอกหรือแก้ไขไฟล์

mod worker;

use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;
use ts_rs::TS;
use uuid::Uuid;
use ve_core::media::{MediaRef, same_path};
use ve_media::FfmpegTools;
use ve_storage::database::Database;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct BinView {
    #[ts(type = "string")]
    pub id: Uuid,
    #[ts(type = "string")]
    pub path: PathBuf,
    pub count: u32,
    /// ไฟล์ที่ยังรออ่านข้อมูล
    pub pending: u32,
    pub unreadable: u32,
    /// ไม่พบโฟลเดอร์ เช่นไดรฟ์ถูกถอด โปรแกรมจะลองใหม่เอง
    pub missing: bool,
    /// มีไฟล์มากเกินขีดจำกัด จึงแสดงไม่ครบ
    pub too_many: bool,
    /// เปลี่ยนทุกครั้งที่รายการไฟล์เปลี่ยน
    pub version: u32,
}

/// มีบางอย่างเปลี่ยน ให้อ่าน [`Library::bins`] ใหม่
#[derive(Debug, Clone, Default)]
pub struct Change {
    /// จำนวนไฟล์ใหม่ที่ปรากฏหลังจากอ่านโฟลเดอร์ครบแล้ว
    pub added: u32,
    pub folder: PathBuf,
}

pub type Sink = Box<dyn Fn(Change) + Send>;

struct Entry {
    size: u64,
    modified_ms: i64,
    /// None เมื่ออ่านไฟล์ไม่ได้
    media: Option<MediaRef>,
    failed_since: Option<Instant>,
}

struct Shelf {
    id: Uuid,
    path: PathBuf,
    /// key เป็นตำแหน่งไฟล์ตัวพิมพ์เล็ก
    files: BTreeMap<String, Entry>,
    pending: usize,
    missing: bool,
    too_many: bool,
    version: u32,
}

impl Shelf {
    fn new(id: Uuid, path: PathBuf) -> Self {
        Self {
            id,
            path,
            files: BTreeMap::new(),
            pending: 0,
            missing: false,
            too_many: false,
            version: 0,
        }
    }

    fn media(&self) -> impl Iterator<Item = &MediaRef> {
        // ไดรฟ์ที่ถูกถอดใช้ไฟล์ไม่ได้ แต่ยังจำข้อมูลไว้เผื่อเสียบกลับ
        let files = (!self.missing).then_some(&self.files);
        let files = files.into_iter().flat_map(BTreeMap::values);
        files.filter_map(|f| f.media.as_ref())
    }

    fn view(&self) -> BinView {
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let failed = |f: &&Entry| {
            let since = f.failed_since;
            since.is_some_and(|t| t.elapsed() >= worker::RETRY_FOR)
        };
        BinView {
            id: self.id,
            path: self.path.clone(),
            count: count(self.media().count()),
            pending: count(self.pending),
            unreadable: count(self.files.values().filter(failed).count()),
            missing: self.missing,
            too_many: self.too_many,
            version: self.version,
        }
    }
}

enum Message {
    Attach(Sink),
    Added(Uuid),
    Removed(Uuid),
    Changed(Uuid),
    Rescan(Uuid),
    Stop,
}

type Shelves = Arc<Mutex<Vec<Shelf>>>;

fn lock(shelves: &Shelves) -> MutexGuard<'_, Vec<Shelf>> {
    shelves.lock().unwrap_or_else(PoisonError::into_inner)
}

/// ทุกคำสั่งกลับทันที การอ่านโฟลเดอร์เกิดใน thread แยก และแจ้งผลผ่าน `Sink`
pub struct Library {
    shelves: Shelves,
    worker: Sender<Message>,
}

impl Library {
    /// `tools` เป็น None เมื่อไม่พบ FFmpeg จะเห็นเฉพาะไฟล์ที่เคยอ่านไว้
    pub fn start(database: Database, tools: Option<FfmpegTools>) -> Self {
        let shelves = Arc::new(Mutex::new(worker::load(&database)));
        let (sender, receiver) = channel();
        let worker = worker::Worker::new(database, Arc::clone(&shelves), sender.clone());
        if let Some(tools) = tools {
            std::thread::spawn(move || worker.run(&tools, &receiver));
        }
        Self {
            shelves,
            worker: sender,
        }
    }

    fn send(&self, message: Message) {
        // ส่งไม่ได้เมื่อไม่มี FFmpeg ซึ่งแจ้งผู้ใช้ไปแล้ว
        let _ = self.worker.send(message);
    }

    pub fn attach(&self, sink: Sink) {
        self.send(Message::Attach(sink));
    }

    /// คืน id ของโฟลเดอร์ ถ้ามีอยู่แล้วคืนของเดิม
    pub fn add(&self, folder: &Path) -> Uuid {
        let folder = std::path::absolute(folder).unwrap_or_else(|_| folder.to_owned());
        let mut shelves = lock(&self.shelves);
        if let Some(known) = shelves.iter().find(|s| same_path(&s.path, &folder)) {
            return known.id;
        }
        let id = Uuid::new_v4();
        shelves.push(Shelf::new(id, folder));
        self.send(Message::Added(id));
        id
    }

    pub fn remove(&self, id: Uuid) {
        lock(&self.shelves).retain(|s| s.id != id);
        self.send(Message::Removed(id));
    }

    pub fn rescan(&self, id: Uuid) {
        self.send(Message::Rescan(id));
    }

    pub fn bins(&self) -> Vec<BinView> {
        lock(&self.shelves).iter().map(Shelf::view).collect()
    }

    /// เรียงตามตำแหน่งไฟล์
    pub fn files(&self, id: Uuid) -> Vec<MediaRef> {
        let shelves = lock(&self.shelves);
        let shelf = shelves.iter().find(|s| s.id == id);
        shelf.map_or_else(Vec::new, |s| s.media().cloned().collect())
    }

    pub fn find(&self, media: Uuid) -> Option<MediaRef> {
        let shelves = lock(&self.shelves);
        let mut all = shelves.iter().flat_map(Shelf::media);
        all.find(|m| m.id == media).cloned()
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // ตัวเฝ้าโฟลเดอร์ถือช่องส่งข้อความอยู่ด้วย thread จึงไม่จบเอง
        self.send(Message::Stop);
    }
}
