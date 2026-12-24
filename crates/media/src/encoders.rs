use crate::{FfmpegTools, MediaError, process};
use serde::Serialize;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum EncoderBackend {
    Nvenc,
    Amf,
    QuickSync,
    Software,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub enum Codec {
    #[serde(rename = "H.264")]
    H264,
    #[serde(rename = "H.265")]
    H265,
    #[serde(rename = "AV1")]
    Av1,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct EncoderStatus {
    pub name: &'static str,
    pub codec: Codec,
    pub backend: EncoderBackend,
    pub usable: bool,
    /// ข้อความจาก FFmpeg เมื่อใช้ไม่ได้
    pub detail: Option<String>,
}

const ENCODERS: [(&str, Codec, EncoderBackend); 12] = [
    ("h264_nvenc", Codec::H264, EncoderBackend::Nvenc),
    ("hevc_nvenc", Codec::H265, EncoderBackend::Nvenc),
    ("av1_nvenc", Codec::Av1, EncoderBackend::Nvenc),
    ("h264_amf", Codec::H264, EncoderBackend::Amf),
    ("hevc_amf", Codec::H265, EncoderBackend::Amf),
    ("av1_amf", Codec::Av1, EncoderBackend::Amf),
    ("h264_qsv", Codec::H264, EncoderBackend::QuickSync),
    ("hevc_qsv", Codec::H265, EncoderBackend::QuickSync),
    ("av1_qsv", Codec::Av1, EncoderBackend::QuickSync),
    ("libopenh264", Codec::H264, EncoderBackend::Software),
    ("libkvazaar", Codec::H265, EncoderBackend::Software),
    ("libsvtav1", Codec::Av1, EncoderBackend::Software),
];

pub fn find(name: &str) -> Option<(Codec, EncoderBackend)> {
    let found = ENCODERS.iter().find(|(n, _, _)| *n == name);
    found.map(|&(_, codec, backend)| (codec, backend))
}

/// ทดลอง encode จริงทุกตัว การมีชื่อใน FFmpeg ไม่ได้แปลว่าเครื่องนี้ใช้ได้
pub fn check_all(tools: &FfmpegTools) -> Vec<EncoderStatus> {
    // แต่ละค่ายลองพร้อมกันได้ แต่ในค่ายเดียวกันลองทีละตัว เพราะการ์ดจอจำกัดจำนวนงานพร้อมกัน
    std::thread::scope(|scope| {
        let jobs: Vec<_> = ENCODERS
            .chunk_by(|a, b| a.2 == b.2)
            .map(|group| {
                scope.spawn(move || group.iter().map(|e| check(tools, *e)).collect::<Vec<_>>())
            })
            .collect();
        let results = jobs.into_iter().filter_map(|j| j.join().ok());
        results.flatten().collect()
    })
}

fn check(
    tools: &FfmpegTools,
    (name, codec, backend): (&'static str, Codec, EncoderBackend),
) -> EncoderStatus {
    let result = trial(tools, name);
    if let Err(e) = &result {
        tracing::info!(encoder = name, "encoder unavailable: {e}");
    }
    EncoderStatus {
        name,
        codec,
        backend,
        usable: result.is_ok(),
        detail: result.err().map(|e| match e {
            MediaError::Failed { stderr } => stderr,
            other => other.to_string(),
        }),
    }
}

fn trial(tools: &FfmpegTools, encoder: &str) -> crate::Result<()> {
    let mut cmd = process::command(&tools.ffmpeg, ["-v", "error", "-nostdin"]);
    cmd.args(["-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30"]);
    cmd.args(["-frames:v", "15", "-pix_fmt", "yuv420p", "-c:v", encoder]);
    // qsv ไม่รับ yuv420p โดยตรง
    if encoder.ends_with("_qsv") {
        cmd.args(["-pix_fmt", "nv12"]);
    }
    cmd.args(["-f", "null", "-"]);
    process::run(cmd).map(drop)
}
