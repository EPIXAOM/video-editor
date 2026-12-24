//! ภาพนิ่งจาก Timeline สำหรับ Freeze Frame และการบันทึกเฟรมเป็นไฟล์ภาพ
//!
//! ใช้ `TimelineVideo` ตัวเดียวกับ Monitor จึงได้เฟรมเดียวกับที่เห็น
//! แต่เปิดไฟล์ต้นฉบับที่ความละเอียดเต็มของ Project ไม่ใช้ proxy

use crate::decode::FrameSize;
use crate::timeline_video::TimelineVideo;
use crate::{FfmpegTools, MediaError, Result, process};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use ve_core::Project;
use ve_core::timeline::Frame;

/// บันทึกภาพของ Timeline ณ `frame` เป็น PNG ขนาดเท่า Project
///
/// เขียนลงไฟล์ชั่วคราวแล้วเปลี่ยนชื่อ ถ้าล้มกลางทางจึงไม่เหลือไฟล์ครึ่ง ๆ ไว้แทนที่ไฟล์เดิม
pub fn save_png(
    tools: &FfmpegTools,
    project: Arc<Project>,
    frame: Frame,
    output: &Path,
) -> Result<()> {
    let settings = &project.settings;
    let size = FrameSize::new(settings.width, settings.height)
        .ok_or(MediaError::NoFrame { seconds: 0.0 })?;
    let mut yuv = Vec::with_capacity(size.yuv420_len());
    TimelineVideo::new(tools.clone(), project.clone(), size, frame).read_into(&mut yuv)?;

    let raw = sibling(output, "yuv.part");
    let part = sibling(output, "png.part");
    std::fs::write(&raw, &yuv)?;
    let mut cmd = process::command(&tools.ffmpeg, ["-v", "error", "-nostdin", "-y"]);
    cmd.args(["-f", "rawvideo", "-pix_fmt", "yuv420p", "-s"]);
    cmd.arg(format!("{}x{}", size.width(), size.height()));
    cmd.arg("-i").arg(&raw);
    // Preview แปลงเป็น BT.709 ช่วงจำกัด จึงต้องแปลงกลับแบบเดียวกัน สีจึงตรงกับ Monitor
    cmd.args([
        "-vf",
        "scale=in_color_matrix=bt709:in_range=limited:out_range=full,format=rgb24",
        "-frames:v",
        "1",
        "-f",
        "image2",
        "-c:v",
        "png",
    ]);
    cmd.arg(&part);
    let result = process::run(cmd).and_then(|_| Ok(std::fs::rename(&part, output)?));
    let _ = std::fs::remove_file(&raw);
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

fn sibling(path: &Path, extension: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".");
    name.push(extension);
    path.with_file_name(name)
}
