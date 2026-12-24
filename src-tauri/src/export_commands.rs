use crate::Tools;
use crate::diagnostics::background;
use crate::dialogs;
use crate::error::UserError;
use crate::state::{AppState, lock};
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use ve_export::{ExportError, ExportSettings, Finished, Progress, export};

type Reply<T> = Result<T, UserError>;

/// คืน None เมื่อผู้ใช้กดยกเลิก Windows ถามเรื่องเขียนทับไฟล์เดิมให้แล้ว
#[tauri::command]
pub async fn pick_export_path(
    window: WebviewWindow,
    state: State<'_, AppState>,
) -> Reply<Option<PathBuf>> {
    let name = state
        .view()
        .map_or_else(String::new, |v| v.name().to_owned());
    background(move || {
        let Some(path) = dialogs::pick_export_path(&window, &name) else {
            return Ok(None);
        };
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
        {
            return Ok(Some(path));
        }
        let mut with_extension = path.into_os_string();
        with_extension.push(".mp4");
        let path = PathBuf::from(with_extension);
        if path.exists() {
            return Err(UserError::logged(
                "EXPORT_NAME_TAKEN",
                "มีไฟล์ชื่อนี้อยู่แล้ว",
                "เลือกชื่ออื่น หรือพิมพ์ชื่อให้ลงท้ายด้วย .mp4 เพื่อเขียนทับ",
                path.display(),
            ));
        }
        Ok(Some(path))
    })
    .await
}

#[tauri::command]
pub fn export_estimate(state: State<'_, AppState>, settings: ExportSettings) -> Reply<f64> {
    let project = state.with_session(|s| Ok(s.history.current()))?;
    let rate = project.settings.frame_rate;
    let bytes = settings
        .estimated_bytes(rate, project.end())
        .map_err(|e| explain(&e))?;
    Ok(bytes as f64)
}

/// คืน None เมื่อผู้ใช้ยกเลิก
#[tauri::command]
pub async fn export_video(
    app: AppHandle,
    settings: ExportSettings,
    progress: Channel<Progress>,
) -> Reply<Option<Finished>> {
    background(move || {
        let state = app.state::<AppState>();
        let tools = app.state::<Tools>();
        let tools = tools.get()?;
        let Some(running) = state.export.start() else {
            return Err(UserError::logged(
                "EXPORT_RUNNING",
                "กำลังส่งออกวิดีโออยู่",
                "รอให้เสร็จหรือกดยกเลิกก่อน",
                "export already running",
            ));
        };
        // ส่งออกจากภาพของโปรเจกต์ ณ ตอนนี้ แก้ไขต่อก็ไม่กระทบไฟล์ที่กำลังทำ
        let project = state.with_session(|s| Ok(s.history.current()))?;
        let report = |p| {
            let _ = progress.send(p);
        };
        match export(tools, &project, &settings, running.cancelled(), report) {
            Ok(finished) => {
                *lock(&state.last_export) = Some(finished.path.clone());
                Ok(Some(finished))
            }
            Err(ExportError::Cancelled) => Ok(None),
            Err(e) => Err(explain(&e)),
        }
    })
    .await
}

#[tauri::command]
pub fn cancel_export(state: State<'_, AppState>) {
    state.export.cancel();
}

/// เปิดได้เฉพาะไฟล์ที่เพิ่งส่งออก หน้าจอส่งตำแหน่งไฟล์มาเองไม่ได้
#[tauri::command]
pub fn show_export(state: State<'_, AppState>, play: bool) -> Reply<()> {
    let path = lock(&state.last_export).clone();
    let path = path.ok_or_else(|| UserError::internal("nothing exported yet"))?;
    if !path.is_file() {
        return Err(ve_media::MediaError::FileMissing(path).into());
    }
    let select = if play { "" } else { "/select," };
    // ชื่อไฟล์ใน Windows มีเครื่องหมาย " ไม่ได้ จึงครอบแบบนี้ได้อย่างปลอดภัย
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("{select}\"{}\"", path.display()))
        .spawn()
        .map_err(UserError::internal)?;
    Ok(())
}

fn gigabytes(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}

fn explain(e: &ExportError) -> UserError {
    const CHOOSE: &str = "เลือกค่าอื่นแล้วลองอีกครั้ง";
    let (code, message, hint): (_, String, String) = match e {
        ExportError::EmptyTimeline => (
            "EXPORT_EMPTY",
            "ยังไม่มีคลิปบน Timeline".into(),
            "วางคลิปก่อนแล้วจึงส่งออก".into(),
        ),
        ExportError::BadSize => (
            "EXPORT_SIZE",
            "ขนาดภาพนี้ส่งออกไม่ได้".into(),
            "ความกว้างและความสูงต้องเป็นเลขคู่ ตั้งแต่ 64 ถึง 8192".into(),
        ),
        ExportError::UnknownEncoder(_) => {
            ("EXPORT_ENCODER", "ไม่รู้จักตัวเข้ารหัสนี้".into(), CHOOSE.into())
        }
        ExportError::MissingMedia(paths) => {
            let names = paths.iter().filter_map(|p| p.file_name());
            let names: Vec<_> = names.map(|n| n.to_string_lossy()).collect();
            (
                "EXPORT_MISSING",
                format!("ไม่พบไฟล์ที่ใช้บน Timeline: {}", names.join(", ")),
                "ย้ายไฟล์กลับที่เดิม หรือลบคลิปของไฟล์นั้นออก".into(),
            )
        }
        ExportError::OverwritesSource(_) => (
            "EXPORT_SOURCE",
            "ชื่อนี้เป็นไฟล์ต้นฉบับที่ใช้อยู่ในโปรเจกต์".into(),
            "ตั้งชื่ออื่น เพื่อไม่ให้ไฟล์ต้นฉบับหาย".into(),
        ),
        ExportError::NotWritable { folder, .. } => (
            "EXPORT_FOLDER",
            format!("เขียนไฟล์ลงใน {} ไม่ได้", folder.display()),
            "ปิดโปรแกรมที่เปิดไฟล์เดิมอยู่ หรือเลือกโฟลเดอร์อื่น เช่น Videos".into(),
        ),
        ExportError::DiskSpace { needed, available } => (
            "EXPORT_SPACE",
            format!(
                "พื้นที่ดิสก์ไม่พอ ไฟล์นี้ใช้ประมาณ {} แต่เหลือ {}",
                gigabytes(*needed),
                gigabytes(*available)
            ),
            "ลบไฟล์ที่ไม่ใช้ เลือกไดรฟ์อื่น หรือลดคุณภาพ".into(),
        ),
        ExportError::DiskFull => (
            "EXPORT_DISK_FULL",
            "ดิสก์เต็มระหว่างส่งออก".into(),
            "ลบไฟล์ที่ไม่ใช้ หรือเลือกไดรฟ์อื่น".into(),
        ),
        ExportError::Encoder { .. } => (
            "EXPORT_ENCODER",
            "ตัวเข้ารหัสที่เลือกทำงานกับวิดีโอนี้ไม่ได้".into(),
            "เลือกตัวเข้ารหัสแบบ CPU หรือลดขนาดภาพ".into(),
        ),
        ExportError::Cancelled => ("EXPORT_CANCELLED", "ยกเลิกแล้ว".into(), CHOOSE.into()),
        ExportError::BadResult(_) => (
            "EXPORT_CHECK",
            "ไฟล์ที่ได้ไม่สมบูรณ์ จึงไม่ได้เก็บไว้".into(),
            "ลองอีกครั้ง หรือเลือกตัวเข้ารหัสอื่น".into(),
        ),
        ExportError::Media(e) => return UserError::media(e),
    };
    UserError::logged(code, &message, &hint, e)
}
