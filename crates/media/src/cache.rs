//! ไฟล์ที่สร้างใหม่ได้จากต้นฉบับ ลบทิ้งเมื่อไรก็ได้

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};
use uuid::Uuid;

/// ไม่ต้องเขียนเวลาใหม่ทุกครั้งที่อ่าน
const TOUCH_AFTER: Duration = Duration::from_secs(60 * 60);
const PARTIAL: &str = "partial";

pub struct Cache {
    pub thumbnails: PathBuf,
    pub waveforms: PathBuf,
    pub proxies: PathBuf,
    limit: AtomicU64,
}

struct Entry {
    path: PathBuf,
    size: u64,
    used: SystemTime,
}

impl Cache {
    pub fn new(dir: &Path, limit: u64) -> Self {
        Self {
            thumbnails: dir.join("thumbnails"),
            waveforms: dir.join("waveforms"),
            proxies: dir.join("proxies"),
            limit: limit.into(),
        }
    }

    pub fn set_limit(&self, bytes: u64) {
        self.limit.store(bytes, Ordering::Relaxed);
    }

    /// ไม่รวมไฟล์ที่กำลังเขียน
    fn entries(&self) -> Vec<Entry> {
        let dirs = [&self.thumbnails, &self.waveforms, &self.proxies];
        let files = dirs.into_iter().filter_map(|d| std::fs::read_dir(d).ok());
        let entries = files.flatten().flatten().filter_map(|file| {
            let info = file.metadata().ok()?;
            let path = file.path();
            (info.is_file() && !is_partial(&path)).then_some(Entry {
                path,
                size: info.len(),
                used: info.modified().ok()?,
            })
        });
        entries.collect()
    }

    pub fn used_bytes(&self) -> u64 {
        self.entries().iter().map(|e| e.size).sum()
    }

    /// ลบไฟล์ที่ไม่ได้ใช้นานสุดจนไม่เกินขนาดที่กำหนด โดยไม่ลบ `keep`
    pub fn trim(&self, keep: Option<&Path>) {
        let mut entries = self.entries();
        let mut total: u64 = entries.iter().map(|e| e.size).sum();
        let limit = self.limit.load(Ordering::Relaxed);
        entries.sort_by_key(|e| e.used);
        let mut removed = 0;
        for entry in entries {
            if total <= limit {
                break;
            }
            // Windows ไม่ยอมให้ลบไฟล์ที่ตัวเล่นเปิดอยู่ จึงข้ามไปได้อย่างปลอดภัย
            if Some(entry.path.as_path()) != keep && std::fs::remove_file(&entry.path).is_ok() {
                total -= entry.size;
                removed += 1;
            }
        }
        if removed > 0 {
            tracing::info!(removed, total, limit, "cache trimmed");
        }
    }

    pub fn clear(&self) {
        for entry in self.entries() {
            let _ = std::fs::remove_file(entry.path);
        }
    }
}

fn is_partial(path: &Path) -> bool {
    path.file_stem()
        .is_some_and(|s| Path::new(s).extension().is_some_and(|e| e == PARTIAL))
}

/// ชื่อชั่วคราวในโฟลเดอร์เดียวกัน คงนามสกุลไว้ให้ FFmpeg รู้ชนิดไฟล์
pub(crate) fn partial(file: &Path) -> PathBuf {
    let extension = file.extension().unwrap_or_default().to_string_lossy();
    file.with_extension(format!("{}.{PARTIAL}.{extension}", Uuid::new_v4()))
}

/// ลบไฟล์ที่ค้างจากการปิดหรือล่มกลางทาง
pub(crate) fn remove_partials(dir: &Path) {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten();
    for path in files.map(|f| f.path()).filter(|p| is_partial(p)) {
        let _ = std::fs::remove_file(path);
    }
}

/// จำว่าเพิ่งใช้ไฟล์นี้ ไฟล์ที่ไม่ได้ใช้นานสุดถูกลบก่อน
pub(crate) fn touch(file: &Path) {
    let old = std::fs::metadata(file).and_then(|m| m.modified());
    let fresh = old.is_ok_and(|t| t.elapsed().is_ok_and(|e| e < TOUCH_AFTER));
    if !fresh && let Ok(file) = File::options().write(true).open(file) {
        let _ = file.set_modified(SystemTime::now());
    }
}

pub(crate) fn load(file: &Path) -> Option<Vec<u8>> {
    let bytes = std::fs::read(file).ok()?;
    touch(file);
    Some(bytes)
}

/// เก็บไม่ได้ไม่ใช่ความผิดพลาด ครั้งหน้าจะสร้างใหม่
pub(crate) fn store(file: &Path, bytes: &[u8]) {
    let write = || {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let partial = partial(file);
        std::fs::write(&partial, bytes)?;
        std::fs::rename(&partial, file)
    };
    if let Err(e) = write() {
        tracing::warn!("cannot write to the cache: {e}");
    }
}

/// พื้นที่ว่างที่ผู้ใช้คนนี้ใช้ได้ None ถ้าถามไม่ได้ เช่น ไดรฟ์เครือข่ายบางแบบ
#[cfg(windows)]
pub fn free_space(folder: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let wide: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: `wide` จบด้วย 0 และ `free` อยู่ตลอดการเรียก
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &raw mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some(free)
}

#[cfg(not(windows))]
pub fn free_space(_: &Path) -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_least_recently_used_files_go_first() {
        let dir = std::env::temp_dir().join(format!("ve-cache-{}", Uuid::new_v4()));
        let cache = Cache::new(&dir, 250);
        let add = |file: PathBuf, hours: u64| {
            store(&file, &[0; 100]);
            let old = SystemTime::now() - Duration::from_secs(hours * 3600);
            let opened = File::options().write(true).open(&file).unwrap();
            opened.set_modified(old).unwrap();
            file
        };
        let oldest = add(cache.proxies.join("a.mov"), 9);
        let used_again = add(cache.waveforms.join("b.peaks"), 8);
        let middle = add(cache.thumbnails.join("c.jpg"), 7);
        let unread = add(cache.thumbnails.join("d.jpg"), 2);
        let writing = partial(&cache.proxies.join("e.mov"));
        std::fs::write(&writing, [0; 100]).unwrap();
        assert_eq!(cache.used_bytes(), 400);

        assert!(load(&used_again).is_some());
        cache.trim(Some(&oldest));
        let left = [&oldest, &used_again, &middle, &unread].map(|f| f.is_file());
        assert_eq!(left, [true, true, false, false]);

        cache.clear();
        assert_eq!(cache.used_bytes(), 0);
        assert!(writing.is_file());
        remove_partials(&cache.proxies);
        assert!(!writing.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
