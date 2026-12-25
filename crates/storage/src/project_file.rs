use crate::{Result, StorageError, atomic, io_at};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use uuid::Uuid;
use ve_core::Project;
use ve_core::timeline::default_tracks;

pub const EXTENSION: &str = "rvproj";
/// v3 (M5) เพิ่มค่าของ track เช่น Lock, Mute และระดับเสียง v0.1 จึงเปิดไม่ได้แทนที่จะทิ้งค่าเหล่านี้
/// v4 (M6) เพิ่มค่าภาพและ Keyframe ของคลิป
/// v5 (M7) เพิ่ม Effect และ Transition ของคลิป
/// v6 (M8) เพิ่ม Effect ชนิด Color และเส้นโค้งของมัน
/// v7 (M9) เพิ่ม Filter, Pan, Gain ก่อน Filter, Master, ระดับเสียงของคลิป และ Transition ของเสียง
/// v8 (M10) เพิ่มคลิปข้อความ
/// v9 เพิ่มแทร็กเสียงที่สองขึ้นไปของไฟล์
/// v10 เพิ่ม Marker และ track คำบรรยาย
pub const SCHEMA_VERSION: u32 = 11;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FileOut<'a> {
    schema_version: u32,
    app_version: &'a str,
    project: &'a Project,
    relative_paths: BTreeMap<Uuid, PathBuf>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileIn {
    project: Project,
    /// ตำแหน่งสื่อเทียบกับไฟล์ Project ใช้เมื่อย้ายทั้งโฟลเดอร์ไปเครื่องอื่น
    #[serde(default)]
    relative_paths: BTreeMap<Uuid, PathBuf>,
}

pub fn save(path: &Path, project: &Project) -> Result<()> {
    let folder = path.parent().unwrap_or(Path::new(""));
    let relative_paths = project
        .media
        .iter()
        .filter_map(|m| {
            let relative = pathdiff::diff_paths(&m.path, folder)?;
            // ไฟล์คนละไดรฟ์ไม่มี path แบบสัมพัทธ์
            relative.is_relative().then_some((m.id, relative))
        })
        .collect();
    let file = FileOut {
        schema_version: SCHEMA_VERSION,
        app_version: env!("CARGO_PKG_VERSION"),
        project,
        relative_paths,
    };
    let json =
        serde_json::to_vec_pretty(&file).map_err(|e| StorageError::Corrupted(e.to_string()))?;
    atomic::write(path, &json)
}

pub fn load(path: &Path) -> Result<Project> {
    let bytes = std::fs::read(path).map_err(|e| match e.kind() {
        ErrorKind::NotFound => StorageError::NotFound(path.to_owned()),
        _ => io_at(path)(e),
    })?;
    let mut project = parse(&bytes, path.parent().unwrap_or(Path::new("")))?;
    // ผู้ใช้อาจเปลี่ยนชื่อไฟล์จาก Explorer ชื่อที่แสดงจึงตามชื่อไฟล์
    if let Some(name) = path.file_stem() {
        project.name = name.to_string_lossy().into_owned();
    }
    Ok(project)
}

pub(crate) fn parse(bytes: &[u8], folder: &Path) -> Result<Project> {
    let corrupted = |e: serde_json::Error| StorageError::Corrupted(e.to_string());
    let mut value: Value = serde_json::from_slice(bytes).map_err(corrupted)?;
    let version = value["schemaVersion"]
        .as_u64()
        .ok_or_else(|| StorageError::Corrupted("missing schemaVersion".into()))?;
    if version > u64::from(SCHEMA_VERSION) {
        return Err(StorageError::NewerVersion {
            found: version,
            supported: SCHEMA_VERSION,
        });
    }
    if version < 2 {
        // v2 เพิ่ม Timeline
        value["project"]["tracks"] = serde_json::to_value(default_tracks()).map_err(corrupted)?;
    }
    let mut file: FileIn = serde_json::from_value(value).map_err(corrupted)?;
    file.project
        .settings
        .validate()
        .map_err(|e| StorageError::Corrupted(e.to_string()))?;
    file.project
        .check_timeline()
        .map_err(StorageError::Corrupted)?;
    for media in &mut file.project.media {
        if !media.path.is_file()
            && let Some(relative) = file.relative_paths.get(&media.id)
            && let Ok(moved) = std::path::absolute(folder.join(relative))
            && moved.is_file()
        {
            media.path = moved;
        }
    }
    Ok(file.project)
}
