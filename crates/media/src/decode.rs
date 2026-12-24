use crate::pipe::Pipe;
use crate::{FfmpegTools, MediaError, Result, process};
use serde::{Deserialize, Serialize};
use std::path::Path;
use ts_rs::TS;
use ve_core::media::FrameRate;
use ve_core::timeline::NORMAL_SPEED;
use ve_core::{Settings, Ticks};

/// ความละเอียดของ Preview เทียบกับโปรเจกต์
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum PreviewQuality {
    Full,
    #[default]
    Half,
    Quarter,
}

/// ขนาดภาพ Preview ต้องเป็นเลขคู่ เพราะ YUV 4:2:0 ย่อสีลงครึ่งหนึ่ง
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameSize {
    width: u32,
    height: u32,
}

impl FrameSize {
    pub fn new(width: u32, height: u32) -> Option<Self> {
        let ok = |n: u32| (2..=8192).contains(&n) && n.is_multiple_of(2);
        (ok(width) && ok(height)).then_some(Self { width, height })
    }

    pub fn width(self) -> u32 {
        self.width
    }

    pub fn height(self) -> u32 {
        self.height
    }

    pub fn yuv420_len(self) -> usize {
        self.width as usize * self.height as usize * 3 / 2
    }

    /// "เต็ม" ไม่เกินจำนวนพิกเซลของ Full HD เพราะการส่ง 4K ไปหน้าจอช้าเกินไป
    /// ระดับอื่นคือส่วนของ Full HD โปรเจกต์ที่เล็กอยู่แล้วจึงไม่ถูกย่อโดยไม่จำเป็น
    pub fn preview(settings: &Settings, quality: PreviewQuality) -> Self {
        const FULL_HD: f64 = 1920.0 * 1080.0;
        let (w, h) = (f64::from(settings.width), f64::from(settings.height));
        let part = match quality {
            PreviewQuality::Full => 1.0,
            PreviewQuality::Half => 0.5,
            PreviewQuality::Quarter => 0.25,
        };
        let scale = ((FULL_HD / (w * h)).sqrt() * part).min(1.0);
        let even = |n: f64| ((n * scale / 2.0).round() as u32 * 2).max(2);
        Self {
            width: even(w),
            height: even(h),
        }
    }

    /// ทำพิกเซลให้เป็นจัตุรัส ย่อให้พอดีกรอบโดยรักษาสัดส่วน แล้วเติมขอบดำ
    fn filter(self) -> String {
        self.fit("yuv420p", "black")
    }

    /// เหมือน [`Self::filter`] แต่ขอบเป็นส่วนโปร่งใส และเก็บความโปร่งใสของภาพเช่น PNG ไว้
    fn layer_filter(self) -> String {
        self.fit("yuva420p", "black@0")
    }

    fn fit(self, format: &str, edge: &str) -> String {
        let (w, h) = (self.width, self.height);
        format!(
            "scale=trunc(iw*sar/2)*2:ih,\
             scale={w}:{h}:force_original_aspect_ratio=decrease:out_color_matrix=bt709:out_range=limited,\
             format={format},pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color={edge},setsar=1"
        )
    }

    /// YUV420 ตามด้วยความทึบรายพิกเซล
    pub fn layer_len(self) -> usize {
        self.yuv420_len() + self.width as usize * self.height as usize
    }
}

/// เฟรมต่อเนื่องแบบ YUV420 ที่อัตราคงที่
pub struct FrameStream {
    pipe: Pipe,
    /// ขนาดของหนึ่งเฟรมเป็น byte
    len: usize,
}

impl FrameStream {
    /// ทั้งไฟล์ตั้งแต่ต้น
    pub fn open(
        tools: &FfmpegTools,
        path: &Path,
        size: FrameSize,
        rate: FrameRate,
    ) -> Result<Self> {
        let filter = format!("fps={}/{}", rate.num, rate.den);
        Self::start(tools, path, &[], &filter, size, false)
    }

    pub fn still(tools: &FfmpegTools, path: &Path, size: FrameSize) -> Result<Self> {
        Self::start(tools, path, &[], "null", size, false)
    }

    /// ภาพนิ่งเป็นชั้นสำหรับซ้อนภาพ ดู [`FrameSize::layer_len`]
    pub fn still_layer(tools: &FfmpegTools, path: &Path, size: FrameSize) -> Result<Self> {
        Self::start(tools, path, &[], "null", size, true)
    }

    /// เฟรมแรกคือภาพที่ปรากฏอยู่ ณ เวลา `source` ของไฟล์
    ///
    /// เริ่มอ่านจาก keyframe ก่อนหน้าโดยไม่ให้ FFmpeg ทิ้งเฟรมเอง (`-noaccurate_seek`)
    /// แล้วให้ `fps` เลือกเฟรมล่าสุดที่ไม่เกินเวลา จึงถูกต้องแม้ไฟล์มีอัตราเฟรมไม่คงที่
    /// ถ้าภาพในไฟล์หมดก่อน จะได้เฟรมสุดท้ายซ้ำไปเรื่อย ๆ
    pub fn at(
        tools: &FfmpegTools,
        path: &Path,
        source: Ticks,
        size: FrameSize,
        rate: FrameRate,
    ) -> Result<Self> {
        Self::at_speed(tools, path, source, size, rate, NORMAL_SPEED)
    }

    /// เหมือน [`Self::at`] แต่เล่นเร็วเป็นร้อยละ `speed` ของปกติ เฟรมที่ได้ยังเป็นอัตรา `rate`
    pub fn at_speed(
        tools: &FfmpegTools,
        path: &Path,
        source: Ticks,
        size: FrameSize,
        rate: FrameRate,
        speed: u32,
    ) -> Result<Self> {
        Self::seek(tools, path, source, size, rate, speed, false)
    }

    /// เหมือน [`Self::at_speed`] แต่เป็นชั้นสำหรับซ้อนภาพ ดู [`FrameSize::layer_len`]
    pub fn layer_at(
        tools: &FfmpegTools,
        path: &Path,
        source: Ticks,
        size: FrameSize,
        rate: FrameRate,
        speed: u32,
    ) -> Result<Self> {
        Self::seek(tools, path, source, size, rate, speed, true)
    }

    fn seek(
        tools: &FfmpegTools,
        path: &Path,
        source: Ticks,
        size: FrameSize,
        rate: FrameRate,
        speed: u32,
        layer: bool,
    ) -> Result<Self> {
        // ไฟล์ที่มี B-frame อาจ seek ไป keyframe ที่เลยเวลาไปแล้ว จึงหาก่อนถึงเล็กน้อย
        const MARGIN_US: i64 = 500_000;
        let start = (source.as_seconds() * 1e6).round() as i64;
        let seek = (start - MARGIN_US).max(0);
        let seek_seconds = format!("{:.6}", seek as f64 / 1e6);
        // MKV เก็บเวลาละเอียดเพียง 1 ms จึงเผื่อ 2 ms ไม่ให้เฟรมที่ปัดเศษขึ้นมาช้าไปหนึ่งช่อง
        // เวลาในไฟล์หารด้วยความเร็วจึงเป็นเวลาบน Timeline แล้วจึงให้ fps เลือกเฟรม
        let filter = format!(
            "tpad=stop_mode=clone:stop=-1,settb=1/1000000,setpts=(PTS-{})*{NORMAL_SPEED}/{speed}-2000,fps={}/{}:round=up:start_time=0",
            start - seek,
            rate.num,
            rate.den
        );
        Self::start(
            tools,
            path,
            &["-noaccurate_seek", "-ss", &seek_seconds],
            &filter,
            size,
            layer,
        )
    }

    fn start(
        tools: &FfmpegTools,
        path: &Path,
        input_args: &[&str],
        filter: &str,
        size: FrameSize,
        layer: bool,
    ) -> Result<Self> {
        if !path.is_file() {
            return Err(MediaError::FileMissing(path.to_owned()));
        }
        let mut cmd = process::command(&tools.ffmpeg, ["-v", "error", "-nostdin"]);
        cmd.args(input_args).arg("-i").arg(path);
        cmd.args(["-map", "0:v:0", "-vf"]);
        let fit = if layer {
            size.layer_filter()
        } else {
            size.filter()
        };
        cmd.arg(format!("{filter},{fit}"));
        cmd.args(["-fps_mode", "passthrough", "-f", "rawvideo", "pipe:1"]);
        let pipe = Pipe::open(cmd)?;
        let len = if layer {
            size.layer_len()
        } else {
            size.yuv420_len()
        };
        Ok(Self { pipe, len })
    }

    /// อ่านเฟรมถัดไปลง `buffer` ต่อท้ายของเดิม คืน false เมื่อจบไฟล์
    pub fn read_into(&mut self, buffer: &mut Vec<u8>) -> Result<bool> {
        let start = buffer.len();
        buffer.resize(start + self.len, 0);
        let complete = self.pipe.read(&mut buffer[start..])? == self.len;
        if !complete {
            buffer.truncate(start);
        }
        Ok(complete)
    }
}

/// ดึงเฟรมแรกที่มีเวลาไม่ก่อน `seconds`
pub fn extract_frame(
    tools: &FfmpegTools,
    path: &Path,
    seconds: f64,
    size: FrameSize,
) -> Result<Vec<u8>> {
    if !path.is_file() {
        return Err(MediaError::FileMissing(path.to_owned()));
    }
    let mut cmd = process::command(&tools.ffmpeg, ["-v", "error", "-nostdin", "-ss"]);
    cmd.arg(format!("{:.6}", seconds.max(0.0)))
        .arg("-i")
        .arg(path);
    cmd.args(["-map", "0:v:0", "-frames:v", "1", "-vf"]);
    cmd.arg(size.filter());
    cmd.args(["-f", "rawvideo", "pipe:1"]);
    let frame = process::run(cmd)?;
    if frame.len() == size.yuv420_len() {
        Ok(frame)
    } else {
        Err(MediaError::NoFrame { seconds })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_size_rejects_odd_and_extreme_values() {
        assert!(FrameSize::new(961, 540).is_none());
        assert!(FrameSize::new(0, 540).is_none());
        assert!(FrameSize::new(960, 100_000).is_none());
        assert_eq!(FrameSize::new(960, 540).unwrap().yuv420_len(), 777_600);
    }
}
