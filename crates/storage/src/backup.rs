//! เก็บไฟล์ Project เวอร์ชันก่อนหน้าทุกครั้งที่บันทึกทับ ไว้ในโฟลเดอร์ข้อมูลของโปรแกรม

use crate::project_file::{self, EXTENSION};
use crate::{Result, StorageError, io_at};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use ve_core::Project;

const KEEP: usize = 20;

#[derive(Debug, Clone)]
pub struct BackupStore {
    dir: PathBuf,
}

#[derive(Debug)]
pub struct Backup {
    /// เวลาที่บันทึกเวอร์ชันนั้น เป็นมิลลิวินาที ใช้เป็นชื่อด้วย
    pub saved_at_ms: u64,
    pub project: Project,
}

impl BackupStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn folder(&self, project: &Path) -> PathBuf {
        // FNV-1a: ชื่อโฟลเดอร์ต้องเหมือนเดิมทุกเวอร์ชันของโปรแกรม
        let name = project.to_string_lossy().to_lowercase();
        let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        });
        self.dir.join(format!("{hash:016x}"))
    }

    /// เรียกก่อนบันทึกทับ ไม่มีไฟล์เดิมก็ไม่ทำอะไร
    pub fn keep(&self, project: &Path) -> Result<()> {
        let Ok(metadata) = std::fs::metadata(project) else {
            return Ok(());
        };
        let modified = metadata.modified().map_err(io_at(project))?;
        let ms = modified.duration_since(UNIX_EPOCH).unwrap_or_default();
        let folder = self.folder(project);
        std::fs::create_dir_all(&folder).map_err(io_at(&folder))?;
        let target = folder.join(format!("{}.{EXTENSION}", ms.as_millis()));
        std::fs::copy(project, &target).map_err(io_at(&target))?;
        for old in self.times(project).into_iter().skip(KEEP) {
            let file = folder.join(format!("{old}.{EXTENSION}"));
            std::fs::remove_file(&file).map_err(io_at(&file))?;
        }
        Ok(())
    }

    /// ใหม่สุดก่อน
    fn times(&self, project: &Path) -> Vec<u64> {
        let entries = std::fs::read_dir(self.folder(project));
        let names = entries.into_iter().flatten().flatten().map(|e| e.path());
        let mut times: Vec<u64> = names
            .filter_map(|p| p.file_stem()?.to_str()?.parse().ok())
            .collect();
        times.sort_unstable_by(|a, b| b.cmp(a));
        times
    }

    /// ใหม่สุดก่อน เวอร์ชันที่อ่านไม่ได้จะถูกข้าม
    pub fn list(&self, project: &Path) -> Vec<Backup> {
        let load = |time| {
            self.load(project, time)
                .inspect_err(|e| tracing::warn!("skipped backup {time}: {e}"))
                .ok()
        };
        self.times(project).into_iter().filter_map(load).collect()
    }

    pub fn load(&self, project: &Path, saved_at_ms: u64) -> Result<Backup> {
        let file = self
            .folder(project)
            .join(format!("{saved_at_ms}.{EXTENSION}"));
        let bytes = std::fs::read(&file).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => StorageError::NotFound(file.clone()),
            _ => io_at(&file)(e),
        })?;
        // ตำแหน่งสื่อแบบสัมพัทธ์อ้างจากไฟล์จริง ไม่ใช่ที่เก็บสำรอง
        let mut found = project_file::parse(&bytes, project.parent().unwrap_or(Path::new("")))?;
        if let Some(name) = project.file_stem() {
            found.name = name.to_string_lossy().into_owned();
        }
        Ok(Backup {
            saved_at_ms,
            project: found,
        })
    }
}

impl Backup {
    pub fn saved_at(&self) -> SystemTime {
        UNIX_EPOCH + Duration::from_millis(self.saved_at_ms)
    }
}
