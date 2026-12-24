//! Auto Save ลงไฟล์แยก ไม่ทับไฟล์ของผู้ใช้ ไฟล์จะถูกลบเมื่อปิด Project ตามปกติ
//! ถ้าเปิดโปรแกรมแล้วยังพบไฟล์ แปลว่าครั้งก่อนปิดไม่ปกติ

use crate::{Result, StorageError, atomic, io_at, project_file};
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use uuid::Uuid;
use ve_core::Project;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SnapshotOut<'a> {
    original: Option<&'a Path>,
    schema_version: u32,
    project: &'a Project,
}

#[derive(Deserialize)]
struct OriginalPath {
    original: Option<PathBuf>,
}

#[derive(Debug)]
pub struct Snapshot {
    pub id: Uuid,
    /// ไฟล์ที่ผู้ใช้เคยบันทึกไว้ ถ้ามี
    pub original: Option<PathBuf>,
    pub project: Project,
    pub saved_at: SystemTime,
}

#[derive(Debug, Clone)]
pub struct RecoveryStore {
    dir: PathBuf,
}

impl RecoveryStore {
    pub fn new(dir: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&dir).map_err(io_at(&dir))?;
        Ok(Self { dir })
    }

    fn file(&self, id: Uuid) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }

    /// `id` เป็นของการเปิดโปรแกรมครั้งนั้น ไม่ใช่ของ Project
    /// เพราะไฟล์ที่ได้จาก Save As มี id ของ Project ซ้ำกัน
    pub fn save(&self, id: Uuid, original: Option<&Path>, project: &Project) -> Result<()> {
        let snapshot = SnapshotOut {
            original,
            schema_version: project_file::SCHEMA_VERSION,
            project,
        };
        let json =
            serde_json::to_vec(&snapshot).map_err(|e| StorageError::Corrupted(e.to_string()))?;
        atomic::write(&self.file(id), &json)
    }

    pub fn load(&self, id: Uuid) -> Result<Snapshot> {
        read(&self.file(id))
    }

    pub fn discard(&self, id: Uuid) -> Result<()> {
        let file = self.file(id);
        match std::fs::remove_file(&file) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(io_at(&file)(e)),
            _ => Ok(()),
        }
    }

    /// ใหม่สุดก่อน ไฟล์ที่อ่านไม่ได้จะข้ามและบันทึกลง log แต่ไม่ลบ
    pub fn list(&self) -> Result<Vec<Snapshot>> {
        let entries = std::fs::read_dir(&self.dir).map_err(io_at(&self.dir))?;
        let mut found: Vec<_> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .filter_map(|p| {
                read(&p)
                    .inspect_err(|e| tracing::warn!("skipped recovery file {}: {e}", p.display()))
                    .ok()
            })
            .collect();
        found.sort_by_key(|s| std::cmp::Reverse(s.saved_at));
        Ok(found)
    }
}

fn read(path: &Path) -> Result<Snapshot> {
    let bytes = std::fs::read(path).map_err(io_at(path))?;
    let saved_at = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .map_err(io_at(path))?;
    let OriginalPath { original } =
        serde_json::from_slice(&bytes).map_err(|e| StorageError::Corrupted(e.to_string()))?;
    let id = path
        .file_stem()
        .and_then(|s| Uuid::parse_str(&s.to_string_lossy()).ok())
        .ok_or_else(|| StorageError::Corrupted("unexpected recovery file name".into()))?;
    Ok(Snapshot {
        id,
        original,
        project: project_file::parse(&bytes, Path::new(""))?,
        saved_at,
    })
}
