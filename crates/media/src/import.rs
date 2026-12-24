//! อ่านข้อมูลไฟล์ที่ผู้ใช้เลือก เพื่อสร้างการอ้างอิงใน Project

use crate::probe::probe;
use crate::relink::is_supported;
use crate::{FfmpegTools, MediaError, Result};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use uuid::Uuid;
use ve_core::media::MediaRef;

/// ตรวจนามสกุลก่อน เพราะ FFprobe เดาไฟล์ข้อความบางชนิดว่าเป็นวิดีโอ
pub const EXTENSIONS: [&str; 16] = [
    "mp4", "m4v", "mkv", "mov", "avi", "webm", "gif", "mp3", "wav", "flac", "aac", "m4a", "png",
    "jpg", "jpeg", "webp",
];

const EDGE_BYTES: u64 = 64 * 1024;

pub fn inspect(tools: &FfmpegTools, path: &Path) -> Result<MediaRef> {
    let path = std::path::absolute(path)?;
    if path.is_dir() {
        return Err(MediaError::IsFolder(path));
    }
    if !path.is_file() {
        return Err(MediaError::FileMissing(path));
    }
    if !is_supported(&path) {
        return Err(MediaError::UnsupportedType(path));
    }
    let info = probe(tools, &path)?;
    let (size_bytes, fingerprint) = fingerprint(&path)?;
    Ok(MediaRef {
        id: Uuid::new_v4(),
        path,
        size_bytes,
        fingerprint,
        info,
    })
}

/// ขนาดไฟล์รวมกับส่วนต้นและท้าย จึงเร็วแม้ไฟล์ใหญ่หลาย GB
pub(crate) fn fingerprint(path: &Path) -> Result<(u64, String)> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut hash = Sha256::new();
    hash.update(size.to_le_bytes());
    let mut edge = Vec::new();
    file.by_ref().take(EDGE_BYTES).read_to_end(&mut edge)?;
    if size > EDGE_BYTES {
        file.seek(SeekFrom::Start((size - EDGE_BYTES).max(EDGE_BYTES)))?;
        file.take(EDGE_BYTES).read_to_end(&mut edge)?;
    }
    hash.update(&edge);
    let hex = hash.finalize()[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok((size, hex))
}

/// จำนวนงานพร้อมกันเมื่อผู้ใช้กำลังรอ
/// FFprobe หนึ่ง process ใช้หนึ่ง core เหลือไว้ครึ่งหนึ่งให้หน้าจอและการเล่น
pub fn foreground_workers() -> usize {
    std::thread::available_parallelism().map_or(4, |n| (n.get() / 2).clamp(2, 8))
}

pub type Inspected = (PathBuf, Result<MediaRef>);

/// อ่านหลายไฟล์พร้อมกัน คืนผลตามลำดับเดิม หรือ None ถ้าถูกยกเลิก
pub fn inspect_all(
    tools: &FfmpegTools,
    paths: Vec<PathBuf>,
    workers: usize,
    cancel: &AtomicBool,
    on_done: impl Fn(usize) + Sync,
) -> Option<Vec<Inspected>> {
    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let results = Mutex::new(Vec::with_capacity(paths.len()));
    std::thread::scope(|scope| {
        for _ in 0..workers.min(paths.len()) {
            scope.spawn(|| {
                while !cancel.load(Ordering::Relaxed) {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = paths.get(index) else { break };
                    let result = inspect(tools, path);
                    if let Ok(mut results) = results.lock() {
                        results.push((index, path.clone(), result));
                    }
                    on_done(done.fetch_add(1, Ordering::Relaxed) + 1);
                }
            });
        }
    });
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let mut results = results.into_inner().ok()?;
    results.sort_by_key(|(index, ..)| *index);
    Some(results.into_iter().map(|(_, p, r)| (p, r)).collect())
}
