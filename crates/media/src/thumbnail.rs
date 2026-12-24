use crate::{FfmpegTools, MediaError, Result, cache, process};
use std::path::Path;
use ve_core::media::MediaRef;

const MAX_WIDTH: u32 = 384;
const MAX_HEIGHT: u32 = 216;

/// คืนภาพ JPEG จาก cache หรือสร้างใหม่ ไฟล์เนื้อหาเดียวกันใช้ภาพร่วมกัน
pub fn load_or_create(tools: &FfmpegTools, media: &MediaRef, dir: &Path) -> Result<Vec<u8>> {
    let file = dir.join(format!("{}-{MAX_WIDTH}.jpg", media.fingerprint));
    if let Some(bytes) = cache::load(&file) {
        return Ok(bytes);
    }
    if media.info.video.is_none() {
        return Err(MediaError::NoVideo(media.path.clone()));
    }
    if !media.path.is_file() {
        return Err(MediaError::FileMissing(media.path.clone()));
    }
    // เฟรมแรกมักเป็นภาพดำ จึงใช้ตำแหน่ง 10% ของความยาว
    let seconds = media.info.duration.map_or(0.0, |d| d.as_seconds() * 0.1);
    let bytes = match extract(tools, &media.path, seconds)? {
        bytes if bytes.is_empty() => extract(tools, &media.path, 0.0)?,
        bytes => bytes,
    };
    if bytes.is_empty() {
        return Err(MediaError::NoFrame { seconds });
    }
    cache::store(&file, &bytes);
    Ok(bytes)
}

fn extract(tools: &FfmpegTools, path: &Path, seconds: f64) -> Result<Vec<u8>> {
    let mut cmd = process::command(&tools.ffmpeg, ["-v", "error", "-nostdin"]);
    // ไฟล์ภาพนิ่งบางชนิดอ่านไม่ได้เมื่อมี -ss
    if seconds > 0.0 {
        cmd.args(["-ss", &format!("{seconds:.3}")]);
    }
    cmd.arg("-i").arg(path);
    cmd.args(["-map", "0:v:0", "-frames:v", "1", "-vf"]);
    cmd.arg(format!(
        "scale={MAX_WIDTH}:{MAX_HEIGHT}:force_original_aspect_ratio=decrease:out_range=full,format=yuvj420p"
    ));
    cmd.args(["-c:v", "mjpeg", "-q:v", "4", "-f", "image2pipe", "pipe:1"]);
    process::run(cmd)
}
