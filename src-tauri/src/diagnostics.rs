//! การวัดผลของ M0: ส่งเฟรมเข้า WebView ทันหรือไม่ seek เร็วแค่ไหน และ encoder ใดใช้ได้

use crate::error::UserError;
use crate::state::{AppState, lock};
use crate::{BenchArgs, Tools};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::mpsc::sync_channel;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::ipc::{Channel, InvokeResponseBody, Response};
use tauri::{AppHandle, State};
use ts_rs::TS;
use ve_core::media::FrameRate;
use ve_media::decode::{FrameSize, FrameStream, extract_frame};
use ve_media::encoders::{self, EncoderStatus};
use ve_media::{FfmpegTools, test_pattern};

type Reply<T> = Result<T, UserError>;

const WIDTH: u32 = 960;
const HEIGHT: u32 = 540;
const FPS: u32 = 30;
const VIDEO_SECONDS: u32 = 60;
const MAX_STREAM_SECONDS: u32 = 3600;
/// หมายเลขเฟรม u32, ว่าง u32, เวลาที่ส่ง f64 (ms) แล้วตามด้วย YUV420
const HEADER_LEN: usize = 16;
/// เฟรมที่ถอดรหัสล่วงหน้า ประมาณ 0.27 วินาที
const PREFETCH: usize = 8;

#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticsInfo {
    auto_run: bool,
    stream_seconds: u32,
    video_frames: u32,
    width: u32,
    height: u32,
    fps: u32,
    header_len: u32,
    release_build: bool,
}

#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct StreamReport {
    sent: u32,
    /// เฟรมที่ถอดรหัสไม่ทันเวลา ใช้แยกว่าช้าที่ FFmpeg หรือที่การส่ง
    decoder_late: u32,
}

#[tauri::command]
pub fn diagnostics_info(bench: State<'_, BenchArgs>) -> DiagnosticsInfo {
    DiagnosticsInfo {
        auto_run: bench.output.is_some(),
        stream_seconds: bench
            .seconds
            .unwrap_or(VIDEO_SECONDS)
            .clamp(1, MAX_STREAM_SECONDS),
        video_frames: VIDEO_SECONDS * FPS,
        width: WIDTH,
        height: HEIGHT,
        fps: FPS,
        header_len: HEADER_LEN as u32,
        release_build: !cfg!(debug_assertions),
    }
}

#[tauri::command]
pub async fn prepare_test_video(app: AppHandle, tools: State<'_, Tools>) -> Reply<()> {
    let tools = tools.get()?.clone();
    let path = test_video(&app)?;
    background(move || {
        if path.is_file() {
            return Ok(());
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(ve_media::MediaError::from)?;
        }
        // สร้างที่ชื่อชั่วคราวก่อน ถ้าถูกปิดกลางคันจะไม่เหลือไฟล์ครึ่งเดียว
        let partial = path.with_extension("partial");
        test_pattern::generate(
            &tools,
            &partial,
            VIDEO_SECONDS,
            &["-c:v", "libopenh264", "-b:v", "12M", "-g", "250"],
        )?;
        std::fs::rename(&partial, &path).map_err(ve_media::MediaError::from)?;
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn run_stream(
    app: AppHandle,
    tools: State<'_, Tools>,
    seconds: u32,
    frames: Channel<InvokeResponseBody>,
) -> Reply<StreamReport> {
    let tools = tools.get()?.clone();
    let path = test_video(&app)?;
    let total = seconds.clamp(1, MAX_STREAM_SECONDS) * FPS;
    background(move || stream(tools, path, total, &frames)).await
}

fn stream(
    tools: FfmpegTools,
    path: PathBuf,
    total: u32,
    frames: &Channel<InvokeResponseBody>,
) -> Reply<StreamReport> {
    let size = preview_size()?;
    let (tx, rx) = sync_channel::<ve_media::Result<Vec<u8>>>(PREFETCH);
    std::thread::spawn(move || {
        // ส่งไม่ได้แปลว่าผู้รับเลิกแล้ว จึงหยุดถอดรหัส
        let _ = decode_looping(&tools, &path, size, |frame| tx.send(frame).is_ok());
    });

    // รอเฟรมแรกก่อนเริ่มจับเวลา
    let mut next = Some(receive(&rx)?);
    let started = Instant::now();
    let mut decoder_late = 0;
    for index in 0..total {
        let mut message = match next.take() {
            Some(frame) => frame,
            None => receive(&rx)?,
        };
        let due = started + Duration::from_secs_f64(f64::from(index) / f64::from(FPS));
        match due.checked_duration_since(Instant::now()) {
            Some(wait) => std::thread::sleep(wait),
            None if index > 0 => decoder_late += 1,
            None => {}
        }
        write_header(&mut message, index);
        frames
            .send(InvokeResponseBody::Raw(message))
            .map_err(UserError::internal)?;
    }
    tracing::info!(total, decoder_late, "stream test sent");
    Ok(StreamReport {
        sent: total,
        decoder_late,
    })
}

fn receive(rx: &std::sync::mpsc::Receiver<ve_media::Result<Vec<u8>>>) -> Reply<Vec<u8>> {
    Ok(rx.recv().map_err(UserError::internal)??)
}

fn decode_looping(
    tools: &FfmpegTools,
    path: &std::path::Path,
    size: FrameSize,
    mut emit: impl FnMut(ve_media::Result<Vec<u8>>) -> bool,
) -> Option<()> {
    let rate = FrameRate { num: FPS, den: 1 };
    loop {
        let mut source = match FrameStream::open(tools, path, size, rate) {
            Ok(source) => source,
            Err(e) => {
                emit(Err(e));
                return None;
            }
        };
        loop {
            let mut message = Vec::with_capacity(HEADER_LEN + size.yuv420_len());
            message.resize(HEADER_LEN, 0);
            match source.read_into(&mut message) {
                Ok(true) => emit(Ok(message)).then_some(())?,
                Ok(false) => break,
                Err(e) => {
                    emit(Err(e));
                    return None;
                }
            }
        }
    }
}

#[tauri::command]
pub async fn seek_frame(app: AppHandle, tools: State<'_, Tools>, index: u32) -> Reply<Response> {
    let tools = tools.get()?.clone();
    let path = test_video(&app)?;
    background(move || {
        // ถอยครึ่งเฟรม เพื่อไม่ให้การปัดเศษเวลาข้ามไปเฟรมถัดไป
        let seconds = (f64::from(index) - 0.5) / f64::from(FPS);
        let frame = extract_frame(&tools, &path, seconds, preview_size()?)?;
        let mut message = vec![0; HEADER_LEN];
        message.extend_from_slice(&frame);
        write_header(&mut message, index);
        Ok(Response::new(message))
    })
    .await
}

/// การ์ดจอที่ใช้ซ้อนภาพ
#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct GraphicsAdapter {
    name: String,
    backend: String,
    /// WARP ของ Windows ซึ่งทำงานด้วย CPU
    software: bool,
    /// สาเหตุถ้าใช้การ์ดจอไม่ได้
    problem: Option<String>,
}

#[tauri::command]
pub async fn graphics_adapter() -> Reply<GraphicsAdapter> {
    background(|| {
        Ok(match ve_render::gpu_info() {
            Ok(info) => GraphicsAdapter {
                name: info.name,
                backend: info.backend,
                software: info.software,
                problem: None,
            },
            Err(e) => GraphicsAdapter {
                name: String::new(),
                backend: String::new(),
                software: false,
                problem: Some(e.to_string()),
            },
        })
    })
    .await
}

#[tauri::command]
pub async fn check_encoders(
    tools: State<'_, Tools>,
    state: State<'_, AppState>,
) -> Reply<Vec<EncoderStatus>> {
    let tools = tools.get()?.clone();
    let all = background(move || Ok(encoders::check_all(&tools))).await?;
    *lock(&state.encoders) = Some(all.clone());
    Ok(all)
}

/// เขียนผลไปที่ไฟล์จาก `--bench` เท่านั้น หน้าเว็บเลือกตำแหน่งไฟล์เองไม่ได้
#[tauri::command]
pub fn finish_bench(
    app: AppHandle,
    bench: State<'_, BenchArgs>,
    report: serde_json::Value,
) -> Reply<()> {
    let Some(output) = &bench.output else {
        return Err(UserError::internal("not started with --bench"));
    };
    let json = serde_json::to_vec_pretty(&report).map_err(UserError::internal)?;
    std::fs::write(output, json).map_err(UserError::internal)?;
    app.exit(0);
    Ok(())
}

fn test_video(app: &AppHandle) -> Reply<PathBuf> {
    let dir = crate::data_dir(app).map_err(UserError::internal)?;
    Ok(dir.join("diagnostics").join("numbered-1080p30-v1.mp4"))
}

fn preview_size() -> Reply<FrameSize> {
    FrameSize::new(WIDTH, HEIGHT).ok_or_else(|| UserError::internal("bad preview size"))
}

fn write_header(message: &mut [u8], index: u32) {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    message[0..4].copy_from_slice(&index.to_le_bytes());
    message[8..16].copy_from_slice(&(now.as_secs_f64() * 1000.0).to_le_bytes());
}

pub async fn background<T: Send + 'static>(
    work: impl FnOnce() -> Reply<T> + Send + 'static,
) -> Reply<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(UserError::internal)?
}
