use std::path::Path;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{Builder, Rotation};
use tracing_subscriber::EnvFilter;

const DAYS_KEPT: usize = 14;

/// ต้องเก็บค่าที่คืนไว้ตลอดอายุโปรแกรม เมื่อถูก drop จะเขียน log ที่ค้างอยู่ให้หมด
pub fn init(dir: &Path) -> Option<WorkerGuard> {
    let file = Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix("video-editor")
        .filename_suffix("log")
        .max_log_files(DAYS_KEPT)
        .build(dir)
        .inspect_err(|e| eprintln!("cannot write logs to {}: {e}", dir.display()))
        .ok()?;
    let (writer, guard) = tracing_appender::non_blocking(file);
    let filter = EnvFilter::try_from_env("VE_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(writer)
        .init();
    Some(guard)
}
