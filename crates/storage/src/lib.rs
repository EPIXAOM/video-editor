//! การเก็บข้อมูลลงดิสก์: ไฟล์ Project, ไฟล์กู้คืน และฐานข้อมูลของโปรแกรม

pub mod assets;
pub mod atomic;
pub mod audio_preset;
pub mod backup;
pub mod database;
pub mod export_preset;
pub mod preset;
pub mod project_file;
pub mod recovery;
pub mod recycle;
mod text_preset;

use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("project file not found: {0}")]
    NotFound(PathBuf),
    #[error("not a valid project file: {0}")]
    Corrupted(String),
    #[error("project schema {found} is newer than supported {supported}")]
    NewerVersion { found: u64, supported: u32 },
    #[error("i/o error at {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("not a valid effect preset: {0}")]
    BadPreset(String),
    #[error("effect preset version {0} is newer than supported")]
    NewerPreset(u64),
    #[error("effect preset {0} does not exist")]
    UnknownPreset(uuid::Uuid),
    #[error("preset names must have 1 to 60 characters")]
    PresetName,
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
}

pub type Result<T> = std::result::Result<T, StorageError>;

fn io_at(path: &Path) -> impl FnOnce(std::io::Error) -> StorageError + '_ {
    move |source| StorageError::Io {
        path: path.to_owned(),
        source,
    }
}
