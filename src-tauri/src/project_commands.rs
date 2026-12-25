use crate::Tools;
use crate::diagnostics::background;
use crate::dialogs;
use crate::error::UserError;
use crate::state::{AppState, Session, SessionView, lock};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager, State, WebviewWindow};
use ts_rs::TS;
use uuid::Uuid;
use ve_core::timeline::{Clip, Frame};
use ve_core::{Command, EditError, History, Project, Settings};
use ve_media::import;
use ve_storage::{StorageError, project_file};

type Reply<T> = Result<T, UserError>;

#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct RecentItem {
    path: String,
    name: String,
    #[ts(type = "number")]
    opened_at: i64,
}

#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryItem {
    #[ts(type = "string")]
    id: Uuid,
    name: String,
    original_path: Option<String>,
    media_count: u32,
    #[ts(type = "number")]
    saved_at: i64,
}

#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct VersionItem {
    /// ใช้เป็นชื่ออ้างอิงของเวอร์ชันด้วย
    #[ts(type = "number")]
    saved_at: u64,
    clip_count: u32,
    #[ts(type = "number")]
    seconds: f64,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct StartInfo {
    recent: Vec<RecentItem>,
    recovery: Vec<RecoveryItem>,
}

pub fn to_ms(time: SystemTime) -> i64 {
    let elapsed = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
}

pub fn stem(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

fn remember(state: &AppState, path: &Path) {
    // รายการล่าสุดเป็นเพียงความสะดวก ถ้าบันทึกไม่ได้ต้องไม่ทำให้งานหลักล้มเหลว
    if let Err(e) = lock(&state.database).add_recent(path, to_ms(SystemTime::now())) {
        tracing::warn!("cannot update recent projects: {e}");
    }
}

#[tauri::command]
pub async fn start_info(state: State<'_, AppState>) -> Reply<StartInfo> {
    let recent = lock(&state.database).recent().unwrap_or_else(|e| {
        tracing::warn!("cannot read recent projects: {e}");
        Vec::new()
    });
    let recovery = state.recovery.list()?;
    Ok(StartInfo {
        recent: recent
            .into_iter()
            .map(|r| RecentItem {
                name: stem(&r.path),
                path: r.path.to_string_lossy().into_owned(),
                opened_at: r.opened_at_ms,
            })
            .collect(),
        recovery: recovery
            .into_iter()
            .map(|s| RecoveryItem {
                id: s.id,
                media_count: u32::try_from(s.project.media.len()).unwrap_or(u32::MAX),
                name: s.original.as_deref().map_or(s.project.name, stem),
                original_path: s.original.map(|p| p.to_string_lossy().into_owned()),
                saved_at: to_ms(s.saved_at),
            })
            .collect(),
    })
}

#[tauri::command]
pub fn session_view(state: State<'_, AppState>) -> Option<SessionView> {
    state.view()
}

#[tauri::command]
pub async fn new_project(
    state: State<'_, AppState>,
    name: String,
    settings: Settings,
) -> Reply<SessionView> {
    let name = name.trim();
    let name = if name.is_empty() {
        "ไม่มีชื่อ"
    } else {
        name
    };
    let history = History::unsaved(Project::new(name.to_owned(), settings)?);
    open_session(&state, Session::new(Uuid::new_v4(), history, None))
}

fn open_session(state: &AppState, session: Session) -> Reply<SessionView> {
    let view = session.view();
    state.replace(Some(session))?;
    Ok(view)
}

/// คืน None เมื่อผู้ใช้กดยกเลิก
#[tauri::command]
pub async fn open_project(app: AppHandle, window: WebviewWindow) -> Reply<Option<SessionView>> {
    background(move || match dialogs::pick_project(&window) {
        Some(path) => open_path(&app, path).map(Some),
        None => Ok(None),
    })
    .await
}

#[tauri::command]
pub async fn open_recent(app: AppHandle, path: PathBuf) -> Reply<SessionView> {
    background(move || open_path(&app, path)).await
}

fn find_sounds(app: &AppHandle, project: &mut Project) {
    // ไม่มี FFmpeg ก็ยังเปิดโปรเจกต์ได้ ข้อผิดพลาดนั้นแจ้งที่อื่นอยู่แล้ว
    if let Ok(tools) = app.state::<Tools>().get() {
        import::find_sounds(tools, &mut project.media);
    }
}

fn open_path(app: &AppHandle, path: PathBuf) -> Reply<SessionView> {
    let state = &app.state::<AppState>();
    let mut project = match project_file::load(&path) {
        Err(e @ StorageError::NotFound(_)) => {
            let _ = lock(&state.database).remove_recent(&path);
            return Err(e.into());
        }
        other => other?,
    };
    find_sounds(app, &mut project);
    remember(state, &path);
    let session = Session::new(Uuid::new_v4(), History::opened(project), Some(path));
    open_session(state, session)
}

/// คืน None เมื่อผู้ใช้กดยกเลิกหน้าต่างเลือกที่บันทึก
#[tauri::command]
pub async fn save_project(
    app: AppHandle,
    window: WebviewWindow,
    choose_path: bool,
) -> Reply<Option<SessionView>> {
    background(move || {
        let state = app.state::<AppState>();
        let (known, name) = state.with_session(|s| {
            let project = s.history.current();
            let name = s.path.as_deref().map_or(project.name.clone(), stem);
            Ok((s.path.clone(), name))
        })?;
        let path = match known {
            Some(path) if !choose_path => path,
            _ => match dialogs::pick_save_path(&window, &name) {
                Some(path) => path,
                None => return Ok(None),
            },
        };
        let view = state.save(path.clone())?;
        remember(&state, &path);
        Ok(Some(view))
    })
    .await
}

#[tauri::command]
pub async fn close_project(state: State<'_, AppState>) -> Reply<()> {
    state.replace(None)
}

#[tauri::command]
pub async fn recover_project(app: AppHandle, id: Uuid) -> Reply<SessionView> {
    background(move || recover(&app, id)).await
}

fn recover(app: &AppHandle, id: Uuid) -> Reply<SessionView> {
    let state = app.state::<AppState>();
    let mut snapshot = state.recovery.load(id)?;
    find_sounds(app, &mut snapshot.project);
    // ถือว่ายังไม่บันทึก เพราะข้อมูลอาจใหม่กว่าไฟล์ของผู้ใช้
    let history = History::unsaved(snapshot.project);
    open_session(&state, Session::new(id, history, snapshot.original))
}

#[tauri::command]
pub async fn discard_recovery(state: State<'_, AppState>, id: Uuid) -> Reply<()> {
    Ok(state.recovery.discard(id)?)
}

#[tauri::command]
pub async fn change_settings(state: State<'_, AppState>, settings: Settings) -> Reply<SessionView> {
    apply(&state, Command::ChangeSettings(settings))
}

fn apply(state: &AppState, command: Command) -> Reply<SessionView> {
    state.with_session(|s| match s.history.apply(command) {
        Ok(()) | Err(EditError::NoChange) => Ok(s.view()),
        Err(e) => Err(e.into()),
    })
}

/// ไฟล์ที่บันทึกไว้ในครั้งก่อน ๆ ใหม่สุดก่อน
#[tauri::command]
pub async fn project_versions(app: AppHandle) -> Reply<Vec<VersionItem>> {
    background(move || {
        let state = app.state::<AppState>();
        let Some(path) = state.with_session(|s| Ok(s.path.clone()))? else {
            return Ok(Vec::new());
        };
        let versions = state.backups.list(&path).into_iter();
        Ok(versions
            .map(|v| {
                let clips: Vec<&Clip> = v.project.tracks.iter().flat_map(|t| &t.clips).collect();
                // ภาพและเสียงที่ลิงก์กันนับเป็นคลิปเดียว
                let separate: HashSet<Uuid> =
                    clips.iter().map(|c| c.link.unwrap_or(c.id)).collect();
                let end: Frame = v.project.end();
                VersionItem {
                    saved_at: v.saved_at_ms,
                    clip_count: u32::try_from(separate.len()).unwrap_or(u32::MAX),
                    seconds: v.project.settings.frame_rate.ticks(end).as_seconds(),
                }
            })
            .collect())
    })
    .await
}

/// เปลี่ยนงานที่เปิดอยู่เป็นเวอร์ชันก่อนหน้า เลิกทำได้ และยังไม่เขียนทับไฟล์
#[tauri::command]
pub async fn restore_version(app: AppHandle, saved_at: u64) -> Reply<SessionView> {
    background(move || {
        let state = app.state::<AppState>();
        let path = state.with_session(|s| Ok(s.path.clone()))?;
        let path = path.ok_or_else(UserError::no_project)?;
        let mut version = state.backups.load(&path, saved_at)?;
        find_sounds(&app, &mut version.project);
        apply(&state, Command::Restore(Box::new(version.project)))
    })
    .await
}

#[tauri::command]
pub async fn undo(state: State<'_, AppState>) -> Reply<SessionView> {
    state.with_session(|s| {
        s.history.undo();
        Ok(s.view())
    })
}

#[tauri::command]
pub async fn redo(state: State<'_, AppState>) -> Reply<SessionView> {
    state.with_session(|s| {
        s.history.redo();
        Ok(s.view())
    })
}
