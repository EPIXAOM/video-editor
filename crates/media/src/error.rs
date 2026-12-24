use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("ffmpeg.exe / ffprobe.exe not found; searched: {searched:?}")]
    ToolsMissing { searched: Vec<PathBuf> },
    #[error("file not found: {0}")]
    FileMissing(PathBuf),
    #[error("unsupported file type: {0}")]
    UnsupportedType(PathBuf),
    #[error("{0} is a folder")]
    IsFolder(PathBuf),
    #[error("cannot start {tool}: {source}")]
    Spawn {
        tool: PathBuf,
        source: std::io::Error,
    },
    #[error("ffmpeg failed: {stderr}")]
    Failed { stderr: String },
    #[error("unreadable media information: {0}")]
    BadProbe(String),
    #[error("no video stream in {0}")]
    NoVideo(PathBuf),
    #[error("no frame at {seconds:.3}s")]
    NoFrame { seconds: f64 },
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    /// ภาพยังออกมาได้ แต่ไม่มีการย่อขยาย หมุน และตัดขอบ
    #[error("graphics rendering failed: {0}")]
    Render(String),
}

impl MediaError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::ToolsMissing { .. } => "FFMPEG_MISSING",
            Self::FileMissing(_) => "MEDIA_MISSING",
            Self::UnsupportedType(_) => "UNSUPPORTED_TYPE",
            Self::IsFolder(_) => "IS_FOLDER",
            Self::Spawn { .. } => "FFMPEG_START_FAILED",
            Self::Failed { .. } => "FFMPEG_FAILED",
            Self::BadProbe(_) => "MEDIA_UNREADABLE",
            Self::NoVideo(_) => "NO_VIDEO_STREAM",
            Self::NoFrame { .. } => "NO_FRAME",
            Self::Io(_) => "IO_ERROR",
            Self::Render(_) => "RENDER_FAILED",
        }
    }
}
