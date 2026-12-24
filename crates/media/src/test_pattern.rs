//! วิดีโอทดสอบที่ฝังหมายเลขเฟรมไว้ในภาพ ใช้พิสูจน์ว่าได้เฟรมที่ต้องการจริง
//!
//! มุมซ้ายบนมีช่อง 16 ช่อง ขาวคือ 1 ดำคือ 0 ช่องซ้ายสุดคือบิตต่ำสุด
//! แต่ละช่องกว้าง 1/60 ของภาพ

use crate::{FfmpegTools, Result, process};
use std::path::Path;

pub const BITS: usize = 16;

/// สร้างวิดีโอ 1920x1080 30 fps พร้อมเสียง
/// ใส่ noise ให้ bitrate ใกล้วิดีโอจริง และใช้ GOP ยาวเพื่อวัด seek ในกรณีที่ช้า
pub fn generate(
    tools: &FfmpegTools,
    output: &Path,
    seconds: u32,
    encoder_args: &[&str],
) -> Result<()> {
    let graph = format!(
        "testsrc2=s=1920x1080:r=30:d={seconds},noise=alls=10:allf=t[bg];\
         nullsrc=s=512x32:r=30:d={seconds},format=yuv420p,\
         geq=lum='16+219*mod(floor(N/pow(2,floor(X/32))),2)':cb=128:cr=128[id];\
         [bg][id]overlay=0:0:format=yuv420,format=yuv420p[v];\
         sine=f=440:r=48000:d={seconds}[a]"
    );
    let mut cmd = process::command(&tools.ffmpeg, ["-v", "error", "-nostdin", "-y"]);
    cmd.args(["-filter_complex", &graph, "-map", "[v]", "-map", "[a]"]);
    cmd.args(encoder_args);
    cmd.args(["-c:a", "aac", "-f", "mp4"]).arg(output);
    process::run(cmd).map(drop)
}

/// อ่านหมายเลขเฟรมจาก Y plane
pub fn read_index(yuv: &[u8], width: usize) -> u32 {
    let block = width / 60;
    (0..BITS)
        .filter(|bit| yuv[(block / 2) * width + bit * block + block / 2] > 128)
        .map(|bit| 1 << bit)
        .sum()
}
