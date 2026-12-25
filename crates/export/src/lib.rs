//! ส่งออก Timeline เป็นไฟล์วิดีโอ โดยใช้ตัวอ่านภาพและเสียงชุดเดียวกับ Preview

mod pipeline;
mod plan;
mod settings;
mod system;
mod verify;

pub use pipeline::{Finished, Phase, Progress, export, mixed_sound};
pub use plan::{Choice, Field, Plan, output_frames, output_size, plan, source_frame};
pub use settings::{ExportRange, ExportSettings};
use std::path::PathBuf;
use ve_media::MediaError;

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("the timeline is empty")]
    EmptyTimeline,
    #[error("the range is outside the timeline")]
    EmptyRange,
    #[error("there is no sound to export")]
    NoSound,
    #[error("width and height must be even and between 64 and 8192")]
    BadSize,
    #[error("these settings do not work together: {0}")]
    Conflict(String),
    #[error("unknown encoder {0}")]
    UnknownEncoder(String),
    #[error("missing source files: {0:?}")]
    MissingMedia(Vec<PathBuf>),
    #[error("{0} is a source file of this project")]
    OverwritesSource(PathBuf),
    #[error("cannot write to {folder}: {source}")]
    NotWritable {
        folder: PathBuf,
        source: std::io::Error,
    },
    #[error("needs about {needed} bytes, {available} available")]
    DiskSpace { needed: u64, available: u64 },
    #[error("the disk is full")]
    DiskFull,
    #[error("encoder {encoder} failed: {detail}")]
    Encoder { encoder: String, detail: String },
    #[error("cancelled")]
    Cancelled,
    #[error("the finished file is not correct: {0}")]
    BadResult(String),
    #[error(transparent)]
    Media(#[from] MediaError),
}
