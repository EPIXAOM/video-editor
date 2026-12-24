use crate::system::StayAwake;
use crate::verify::{self, Expected};
use crate::{ExportError, ExportSettings};
use serde::Serialize;
use std::collections::{HashSet, VecDeque};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant};
use ts_rs::TS;
use ve_core::Project;
use ve_core::media::same_path;
use ve_media::cache::free_space;
use ve_media::decode::FrameSize;
use ve_media::pipe::Sink;
use ve_media::timeline_audio::{CHANNELS, TimelineAudio};
use ve_media::timeline_video::TimelineVideo;
use ve_media::{FfmpegTools, MediaError, process};

const REPORT_EVERY: Duration = Duration::from_millis(200);
/// ช่วงเวลาที่ใช้คิดความเร็ว
const SPEED_WINDOW: Duration = Duration::from_secs(5);
/// เฟรมที่ถอดรหัสรอไว้ ให้การถอดและเข้ารหัสทำงานพร้อมกัน
const FRAMES_AHEAD: usize = 4;
const AUDIO_BLOCK: usize = 8192;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export, rename = "ExportPhase")]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Preparing,
    Audio,
    Video,
    Verifying,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, rename = "ExportProgress")]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub phase: Phase,
    #[ts(type = "number")]
    pub frame: i64,
    #[ts(type = "number")]
    pub total: i64,
    /// เฟรมต่อวินาทีที่ทำได้ใน 5 วินาทีล่าสุด
    pub speed: Option<f64>,
    pub seconds_left: Option<f64>,
    /// ขนาดไฟล์ที่เขียนลงดิสก์แล้ว
    #[ts(type = "number")]
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, rename = "ExportFinished")]
#[serde(rename_all = "camelCase")]
pub struct Finished {
    #[ts(type = "string")]
    pub path: PathBuf,
    #[ts(type = "number")]
    pub bytes: u64,
    #[ts(type = "number")]
    pub frames: i64,
    pub seconds: f64,
}

/// ไฟล์ชั่วคราวที่ถูกลบเสมอ ไม่ว่าจะเสร็จ ยกเลิก หรือผิดพลาด
struct Temporary(PathBuf);

impl Temporary {
    /// ชื่อที่ยังไม่มีใครใช้ จะได้ไม่ทับไฟล์ของผู้ใช้
    fn beside(output: &Path, suffix: &str) -> Self {
        let mut number = 0;
        loop {
            let mut name = OsString::from(output);
            if number > 0 {
                name.push(format!(".{number}"));
            }
            name.push(suffix);
            let path = PathBuf::from(name);
            if !path.exists() {
                return Self(path);
            }
            number += 1;
        }
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        // FFmpeg เพิ่งถูกปิด Windows อาจยังไม่คืนไฟล์ทันที
        for _ in 0..20 {
            match std::fs::remove_file(&self.0) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                _ => return,
            }
        }
        tracing::warn!("cannot remove {}", self.0.display());
    }
}

struct Job<'a> {
    tools: &'a FfmpegTools,
    project: &'a Arc<Project>,
    settings: &'a ExportSettings,
    size: FrameSize,
    total: i64,
    cancel: &'a AtomicBool,
}

/// ส่งออกจนเสร็จ ไฟล์ปลายทางจะปรากฏหรือถูกแทนที่ก็ต่อเมื่อผ่านการตรวจแล้วเท่านั้น
pub fn export(
    tools: &FfmpegTools,
    project: &Arc<Project>,
    settings: &ExportSettings,
    cancel: &AtomicBool,
    mut report: impl FnMut(Progress),
) -> Result<Finished, ExportError> {
    let started = Instant::now();
    let _awake = StayAwake::new();
    let job = Job {
        tools,
        project,
        settings,
        size: settings.size()?,
        total: project.end(),
        cancel,
    };
    let phase = |phase, frame, bytes| Progress {
        phase,
        frame,
        total: job.total,
        speed: None,
        seconds_left: None,
        bytes,
    };
    report(phase(Phase::Preparing, 0, 0));
    job.check_inputs()?;
    let partial = Temporary::beside(&settings.output, ".partial");
    job.check_output(&partial.0)?;
    job.try_encoder()?;
    job.stop_if_cancelled()?;

    let has_audio = project.audible().any(|t| !t.clips.is_empty());
    let audio = has_audio.then(|| Temporary::beside(&settings.output, ".audio.partial"));
    if let Some(audio) = &audio {
        report(phase(Phase::Audio, 0, 0));
        job.encode_audio(&audio.0)?;
    }
    let audio_path = audio.as_ref().map(|a| a.0.as_path());
    job.encode_video(audio_path, &partial.0, &mut report)?;

    let bytes = std::fs::metadata(&partial.0).map_or(0, |m| m.len());
    report(phase(Phase::Verifying, job.total, bytes));
    let expected = Expected {
        size: job.size,
        rate: project.settings.frame_rate,
        frames: job.total,
        audio: has_audio,
    };
    verify::check(tools, &partial.0, &expected)?;
    job.stop_if_cancelled()?;
    std::fs::rename(&partial.0, &settings.output).map_err(|e| job.not_writable(e))?;
    let finished = Finished {
        path: settings.output.clone(),
        bytes,
        frames: job.total,
        seconds: started.elapsed().as_secs_f64(),
    };
    tracing::info!(?finished, encoder = settings.encoder, "export finished");
    Ok(finished)
}

/// ผสมเสียงทั้ง Timeline ส่งทีละก้อนก่อนเข้ารหัส
fn mix(
    tools: &FfmpegTools,
    project: &Arc<Project>,
    mut write: impl FnMut(&[f32]) -> Result<(), ExportError>,
) -> Result<(), ExportError> {
    let (rate, sample_rate) = (project.settings.frame_rate, project.settings.sample_rate);
    let mut audio = TimelineAudio::new(tools.clone(), project.clone(), sample_rate, 0);
    let mut left = rate.samples(project.end(), sample_rate) as usize * CHANNELS;
    let mut samples = vec![0.0_f32; AUDIO_BLOCK * CHANNELS];
    while left > 0 {
        let block = &mut samples[..left.min(AUDIO_BLOCK * CHANNELS)];
        audio.read(block)?;
        write(block)?;
        left -= block.len();
    }
    Ok(())
}

/// เสียงทั้งหมดที่ Export ส่งเข้ารหัส ใช้ตรวจว่าตรงกับ Preview
pub fn mixed_sound(tools: &FfmpegTools, project: &Arc<Project>) -> Result<Vec<f32>, ExportError> {
    let mut all = Vec::new();
    mix(tools, project, |block| {
        all.extend_from_slice(block);
        Ok(())
    })?;
    Ok(all)
}

impl Job<'_> {
    fn stop_if_cancelled(&self) -> Result<(), ExportError> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(ExportError::Cancelled);
        }
        Ok(())
    }

    fn check_inputs(&self) -> Result<(), ExportError> {
        if self.total == 0 {
            return Err(ExportError::EmptyTimeline);
        }
        let output = &self.settings.output;
        let mut media = self.project.media.iter();
        if let Some(m) = media.find(|m| same_path(&m.path, output)) {
            return Err(ExportError::OverwritesSource(m.path.clone()));
        }
        let clips = self.project.tracks.iter().flat_map(|t| &t.clips);
        let used: HashSet<_> = clips.map(|c| c.media_id).collect();
        let media = self.project.media.iter().filter(|m| used.contains(&m.id));
        let missing: Vec<_> = media
            .filter(|m| !m.path.is_file())
            .map(|m| m.path.clone())
            .collect();
        if missing.is_empty() {
            Ok(())
        } else {
            Err(ExportError::MissingMedia(missing))
        }
    }

    fn folder(&self) -> &Path {
        self.settings.output.parent().unwrap_or(Path::new(""))
    }

    fn not_writable(&self, source: std::io::Error) -> ExportError {
        if source.kind() == std::io::ErrorKind::StorageFull {
            return ExportError::DiskFull;
        }
        ExportError::NotWritable {
            folder: self.folder().to_owned(),
            source,
        }
    }

    fn check_output(&self, partial: &Path) -> Result<(), ExportError> {
        std::fs::File::create(partial).map_err(|e| self.not_writable(e))?;
        // ไฟล์เดิมที่เปิดค้างในโปรแกรมอื่นหรือตั้งเป็นอ่านอย่างเดียว ต้องรู้ก่อนเริ่ม ไม่ใช่ตอนจบ
        let output = &self.settings.output;
        if output.exists() {
            let mut options = std::fs::OpenOptions::new();
            let opened = options.write(true).open(output);
            opened.map_err(|e| self.not_writable(e))?;
        }
        let rate = self.project.settings.frame_rate;
        let needed = self.settings.estimated_bytes(rate, self.total)?;
        match free_space(self.folder()) {
            Some(available) if !enough_space(needed, available) => {
                Err(ExportError::DiskSpace { needed, available })
            }
            _ => Ok(()),
        }
    }

    fn encoder_failed(&self, e: MediaError) -> ExportError {
        match e {
            MediaError::Failed { stderr } if is_disk_full(&stderr) => ExportError::DiskFull,
            MediaError::Failed { stderr } => ExportError::Encoder {
                encoder: self.settings.encoder.clone(),
                detail: stderr,
            },
            other => other.into(),
        }
    }

    /// ลองกับค่าจริงก่อน เพราะ encoder ของการ์ดจอจำกัดขนาดภาพต่างกัน
    fn try_encoder(&self) -> Result<(), ExportError> {
        let rate = self.project.settings.frame_rate;
        let mut cmd = process::command(&self.tools.ffmpeg, ["-v", "error", "-nostdin"]);
        cmd.args(["-f", "lavfi", "-i"]).arg(format!(
            "color=black:s={}x{}:r={}/{}",
            self.size.width(),
            self.size.height(),
            rate.num,
            rate.den
        ));
        cmd.args(["-frames:v", "10"]);
        cmd.args(self.settings.encoder_args(rate)?);
        cmd.args(["-f", "null", "-"]);
        process::run(cmd)
            .map(drop)
            .map_err(|e| self.encoder_failed(e))
    }

    /// เข้ารหัสเสียงก่อน เพราะส่งภาพและเสียงดิบเข้า FFmpeg ทาง stdin พร้อมกันไม่ได้
    fn encode_audio(&self, output: &Path) -> Result<(), ExportError> {
        let sample_rate = self.project.settings.sample_rate;
        let mut cmd = process::command(&self.tools.ffmpeg, ["-v", "error", "-y"]);
        cmd.args(["-f", "f32le", "-ar", &sample_rate.to_string(), "-ac", "2"]);
        cmd.args(["-i", "pipe:0"]);
        cmd.args(ExportSettings::audio_args());
        cmd.args(["-f", "mp4"]).arg(output);
        let mut sink = Sink::open(cmd)?;

        let mut bytes = Vec::new();
        mix(self.tools, self.project, |block| {
            self.stop_if_cancelled()?;
            bytes.clear();
            bytes.extend(block.iter().flat_map(|s| s.to_le_bytes()));
            sink.write(&bytes).map_err(|e| self.encoder_failed(e))
        })?;
        sink.finish().map_err(|e| self.encoder_failed(e))
    }

    fn encode_video(
        &self,
        audio: Option<&Path>,
        output: &Path,
        report: &mut impl FnMut(Progress),
    ) -> Result<(), ExportError> {
        let rate = self.project.settings.frame_rate;
        let mut cmd = process::command(&self.tools.ffmpeg, ["-v", "error", "-y"]);
        cmd.args(["-f", "rawvideo", "-pix_fmt", "yuv420p", "-video_size"]);
        cmd.arg(format!("{}x{}", self.size.width(), self.size.height()));
        cmd.arg("-framerate")
            .arg(format!("{}/{}", rate.num, rate.den));
        cmd.args(["-color_range", "tv", "-colorspace", "bt709"]);
        cmd.args(["-i", "pipe:0"]);
        if let Some(audio) = audio {
            cmd.arg("-i").arg(audio);
            cmd.args(["-map", "0:v", "-map", "1:a", "-c:a", "copy"]);
        }
        cmd.args(self.settings.encoder_args(rate)?);
        cmd.args(["-movflags", "+faststart", "-f", "mp4"]);
        cmd.arg(output);
        let mut sink = Sink::open(cmd)?;

        let mut meter = Meter::new(self.total);
        std::thread::scope(|scope| {
            let (out, frames) = sync_channel(FRAMES_AHEAD);
            let mut video =
                TimelineVideo::new(self.tools.clone(), self.project.clone(), self.size, 0);
            scope.spawn(move || {
                for _ in 0..self.total {
                    let mut frame = Vec::with_capacity(self.size.yuv420_len());
                    let result = video.read_into(&mut frame).map(|_| frame);
                    let failed = result.is_err();
                    // ส่งไม่ได้แปลว่าฝั่งเข้ารหัสหยุดแล้ว
                    if out.send(result).is_err() || failed {
                        return;
                    }
                }
            });
            // `frames` ถูกทิ้งเมื่อออกจากลูป ไม่อย่างนั้น thread ข้างบนจะรอส่งตลอดไป
            for (done, frame) in (1..).zip(frames) {
                self.stop_if_cancelled()?;
                sink.write(&frame?).map_err(|e| self.encoder_failed(e))?;
                if let Some((speed, seconds_left)) = meter.add(done) {
                    report(Progress {
                        phase: Phase::Video,
                        frame: done,
                        total: self.total,
                        speed,
                        seconds_left,
                        bytes: std::fs::metadata(output).map_or(0, |m| m.len()),
                    });
                }
            }
            Ok::<(), ExportError>(())
        })?;
        sink.finish().map_err(|e| self.encoder_failed(e))
    }
}

/// คิดความเร็วจากช่วงล่าสุด เวลาที่เหลือจึงตามความจริงเมื่อความยากของภาพเปลี่ยน
struct Meter {
    total: i64,
    reported: Option<Instant>,
    history: VecDeque<(Instant, i64)>,
}

impl Meter {
    fn new(total: i64) -> Self {
        Self {
            total,
            reported: None,
            history: VecDeque::from([(Instant::now(), 0)]),
        }
    }

    /// คืน (เฟรมต่อวินาที, วินาทีที่เหลือ) เมื่อถึงเวลารายงาน
    fn add(&mut self, frame: i64) -> Option<(Option<f64>, Option<f64>)> {
        let now = Instant::now();
        let due = self.reported.is_none_or(|t| now - t >= REPORT_EVERY);
        if !due && frame < self.total {
            return None;
        }
        self.reported = Some(now);
        self.history.push_back((now, frame));
        while self.history.len() > 2 && now - self.history[1].0 > SPEED_WINDOW {
            self.history.pop_front();
        }
        let (since, first) = self.history[0];
        let elapsed = (now - since).as_secs_f64();
        let speed = (elapsed > 0.5).then(|| (frame - first) as f64 / elapsed);
        let left = speed
            .filter(|s| *s > 0.0)
            .map(|s| (self.total - frame) as f64 / s);
        Some((speed, left))
    }
}

/// เผื่อที่ว่างไว้ให้ Windows และค่าประเมินที่คลาดเคลื่อน
fn enough_space(needed: u64, available: u64) -> bool {
    const RESERVE: u64 = 200_000_000;
    available >= needed + needed / 5 + RESERVE
}

fn is_disk_full(stderr: &str) -> bool {
    stderr.contains("No space left on device") || stderr.contains("not enough space on the disk")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_space_rules() {
        assert!(enough_space(1_000_000_000, 1_400_000_000));
        assert!(!enough_space(1_000_000_000, 1_399_999_999));
        assert!(is_disk_full(
            "av_interleaved_write_frame(): No space left on device"
        ));
        assert!(!is_disk_full("OpenEncodeSessionEx failed"));
    }
}
