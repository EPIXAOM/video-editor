use crate::{MediaError, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct FfmpegTools {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl FfmpegTools {
    /// หา FFmpeg ที่มากับโปรแกรมเท่านั้น ไม่ใช้ตัวใน PATH
    /// เพราะเวอร์ชันและ license ของตัวนั้นควบคุมไม่ได้
    pub fn locate(bundled_dir: Option<&Path>) -> Result<Self> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        candidates.extend(bundled_dir.map(Path::to_path_buf));
        if let Ok(exe) = std::env::current_exe() {
            // ระหว่างพัฒนา exe อยู่ใน target/ จึงไล่ขึ้นไปหา vendor/ ของโปรเจกต์
            candidates.extend(exe.ancestors().skip(1).map(|d| d.join("vendor/ffmpeg/bin")));
        }
        Self::from_candidates(candidates)
    }

    fn from_candidates(candidates: Vec<PathBuf>) -> Result<Self> {
        for dir in &candidates {
            let ffmpeg = dir.join("ffmpeg.exe");
            let ffprobe = dir.join("ffprobe.exe");
            if ffmpeg.is_file() && ffprobe.is_file() {
                return Ok(Self { ffmpeg, ffprobe });
            }
        }
        Err(MediaError::ToolsMissing {
            searched: candidates,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_tools_report_where_we_looked() {
        let dir = PathBuf::from("Z:/no/such/dir");
        match FfmpegTools::from_candidates(vec![dir.clone()]) {
            Err(MediaError::ToolsMissing { searched }) => assert_eq!(searched, vec![dir]),
            other => panic!("unexpected: {other:?}"),
        }
    }
}
