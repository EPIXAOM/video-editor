//! หาไฟล์สื่อในโฟลเดอร์ และตามหาไฟล์ที่ถูกย้าย

use crate::import::{EXTENSIONS, fingerprint};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;
use ve_core::media::MediaRef;

/// กันการเลือกทั้งไดรฟ์โดยไม่ตั้งใจ
pub const MAX_FILES: usize = 20_000;

pub fn is_supported(path: &Path) -> bool {
    path.extension().is_some_and(|e| {
        let e = e.to_string_lossy().to_lowercase();
        EXTENSIONS.contains(&e.as_str())
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundFile {
    pub path: PathBuf,
    pub size: u64,
    pub modified_ms: i64,
}

pub fn files_in(folder: &Path, cancel: &AtomicBool) -> Vec<PathBuf> {
    let found = scan(folder, cancel).into_iter();
    found.map(|f| f.path).collect()
}

/// ไฟล์ที่โปรแกรมรองรับในโฟลเดอร์และโฟลเดอร์ย่อย เรียงตามชื่อ
/// โฟลเดอร์ที่ไม่มีสิทธิ์อ่านจะถูกข้าม และไม่ตามลิงก์ จึงไม่วนไม่รู้จบ
/// หยุดเมื่อครบ [`MAX_FILES`] หรือถูกยกเลิก
pub fn scan(folder: &Path, cancel: &AtomicBool) -> Vec<FoundFile> {
    let mut found = Vec::new();
    let mut waiting = vec![folder.to_owned()];
    while let Some(folder) = waiting.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let entries = match std::fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) => {
                tracing::warn!("cannot read folder {}: {e}", folder.display());
                continue;
            }
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                waiting.push(path);
            } else if kind.is_file() && is_supported(&path) {
                // Windows ส่งข้อมูลนี้มาพร้อมรายชื่อ จึงไม่ต้องเปิดไฟล์
                let Ok(metadata) = entry.metadata() else {
                    continue;
                };
                let modified = metadata.modified().ok();
                let since = modified.and_then(|t| t.duration_since(UNIX_EPOCH).ok());
                let ms = since.unwrap_or_default().as_millis();
                found.push(FoundFile {
                    path,
                    size: metadata.len(),
                    modified_ms: i64::try_from(ms).unwrap_or(i64::MAX),
                });
                if found.len() == MAX_FILES {
                    tracing::warn!("stopped at {MAX_FILES} files");
                    found.sort_by(|a, b| a.path.cmp(&b.path));
                    return found;
                }
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

/// เมื่อผู้ใช้ชี้ว่า `old` ย้ายไปที่ `new` หาไฟล์อื่นที่ย้ายไปด้วยกัน
/// จับคู่เฉพาะไฟล์ที่เนื้อหาตรงกัน ชื่อเหมือนกันอย่างเดียวไม่พอ
pub fn find_moved<'a>(
    missing: impl IntoIterator<Item = &'a MediaRef>,
    old: &Path,
    new: &Path,
    cancel: &AtomicBool,
) -> Vec<MediaRef> {
    let (old_root, new_root) = roots(old, new);
    let beside = new.parent().unwrap_or(new);
    let mut by_name: Option<HashMap<String, Vec<PathBuf>>> = None;
    let mut found = Vec::new();
    for media in missing {
        let file_name = media.path.file_name().unwrap_or_default();
        let same_place = strip(&media.path, &old_root).map(|rest| new_root.join(rest));
        let direct = same_place.into_iter().chain([beside.join(file_name)]);
        let mut hit = direct.into_iter().find(|p| same_content(p, media));
        if hit.is_none() {
            // ค้นทั้งโฟลเดอร์ย่อยเมื่อจำเป็นเท่านั้น
            let index = by_name.get_or_insert_with(|| {
                let mut index: HashMap<String, Vec<PathBuf>> = HashMap::new();
                for path in files_in(beside, cancel) {
                    let name = path.file_name().map(lower).unwrap_or_default();
                    index.entry(name).or_default().push(path);
                }
                index
            });
            let same_name = index.get(&lower(file_name)).into_iter().flatten();
            hit = same_name
                .into_iter()
                .find(|p| same_content(p, media))
                .cloned();
        }
        if let Some(path) = hit {
            found.push(MediaRef {
                path,
                ..media.clone()
            });
        }
    }
    found
}

fn same_content(path: &Path, media: &MediaRef) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == media.size_bytes)
        && fingerprint(path).is_ok_and(|(_, f)| f == media.fingerprint)
}

fn lower(name: &OsStr) -> String {
    name.to_string_lossy().to_lowercase()
}

/// ตัดส่วนท้ายที่เหมือนกันออก เหลือโฟลเดอร์ที่ถูกย้ายจริง
fn roots(old: &Path, new: &Path) -> (PathBuf, PathBuf) {
    let (mut old, mut new) = (old.to_owned(), new.to_owned());
    while let (Some(a), Some(b)) = (old.file_name(), new.file_name()) {
        if lower(a) != lower(b) {
            break;
        }
        old.pop();
        new.pop();
    }
    (old, new)
}

fn strip(path: &Path, root: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    for wanted in root.components() {
        let found: Component = parts.next()?;
        if lower(found.as_os_str()) != lower(wanted.as_os_str()) {
            return None;
        }
    }
    Some(parts.as_path().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_moved_folder_is_found_from_one_file() {
        let (old, new) = roots(
            Path::new("C:/Work/Trip/day1/a.mp4"),
            Path::new("D:/Archive/trip/Day1/a.mp4"),
        );
        assert_eq!(old, Path::new("C:/Work"));
        assert_eq!(new, Path::new("D:/Archive"));
        let rest = strip(Path::new("c:/work/Trip/day2/b.mp4"), &old);
        assert_eq!(rest, Some("Trip/day2/b.mp4".into()));
        assert_eq!(strip(Path::new("C:/Other/b.mp4"), &old), None);
    }
}
