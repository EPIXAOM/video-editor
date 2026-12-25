use crate::Tools;
use crate::diagnostics::background;
use crate::dialogs;
use crate::error::UserError;
use crate::state::{AppState, SessionView};
use serde::Serialize;
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::ipc::{Channel, Response};
use tauri::{AppHandle, Manager, State, WebviewWindow};
use ts_rs::TS;
use uuid::Uuid;
use ve_core::media::MediaRef;
use ve_core::{Command, EditError};
use ve_media::{MediaError, import, relink, thumbnail};

type Reply<T> = Result<T, UserError>;

#[derive(Clone, Serialize, TS)]
#[ts(export)]
pub struct ImportProgress {
    done: u32,
    total: u32,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct ImportFailure {
    path: String,
    error: UserError,
}

#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    added: u32,
    already_present: u32,
    failures: Vec<ImportFailure>,
    cancelled: bool,
    view: SessionView,
}

/// คืน None เมื่อผู้ใช้กดยกเลิกหน้าต่างเลือกไฟล์
#[tauri::command]
pub async fn import_dialog(
    app: AppHandle,
    window: WebviewWindow,
    into: Option<Uuid>,
    progress: Channel<ImportProgress>,
) -> Reply<Option<ImportReport>> {
    background(move || {
        let paths = dialogs::pick_media(&window);
        if paths.is_empty() {
            return Ok(None);
        }
        import_files(&app, paths, into, &progress).map(Some)
    })
    .await
}

/// นำเข้าทุกไฟล์ที่รองรับ รวมโฟลเดอร์ย่อย และจัดเป็นโฟลเดอร์แบบเดียวกันในโปรเจกต์
#[tauri::command]
pub async fn import_folder_dialog(
    app: AppHandle,
    window: WebviewWindow,
    into: Option<Uuid>,
    progress: Channel<ImportProgress>,
) -> Reply<Option<ImportReport>> {
    background(move || {
        let folders = dialogs::pick_media_folder(&window);
        if folders.is_empty() {
            return Ok(None);
        }
        import_files(&app, folders, into, &progress).map(Some)
    })
    .await
}

/// สำหรับไฟล์หรือโฟลเดอร์ที่ลากมาวาง
#[tauri::command]
pub async fn import_paths(
    app: AppHandle,
    paths: Vec<PathBuf>,
    into: Option<Uuid>,
    progress: Channel<ImportProgress>,
) -> Reply<ImportReport> {
    background(move || import_files(&app, paths, into, &progress)).await
}

#[tauri::command]
pub fn cancel_import(state: State<'_, AppState>) {
    state.import.cancel();
}

fn import_files(
    app: &AppHandle,
    paths: Vec<PathBuf>,
    into: Option<Uuid>,
    progress: &Channel<ImportProgress>,
) -> Reply<ImportReport> {
    let state = app.state::<AppState>();
    let tools = app.state::<Tools>();
    let tools = tools.get()?;
    let Some(running) = state.import.start() else {
        return Err(UserError::logged(
            "IMPORT_RUNNING",
            "กำลังนำเข้าไฟล์ชุดก่อนอยู่",
            "รอให้เสร็จหรือกดยกเลิกก่อน",
            "import already running",
        ));
    };
    let (session_id, project) = state.with_session(|s| Ok((s.id, s.history.current())))?;

    // จำนวน 0 คือยังค้นหาไฟล์ในโฟลเดอร์อยู่
    let _ = progress.send(ImportProgress { done: 0, total: 0 });
    let paths = expand_folders(paths, running.cancelled())?;
    let lower = |path: &Path| path.to_string_lossy().to_lowercase();
    let present = project.media.iter().map(|m| (lower(&m.path), m.id));
    let present: HashMap<String, Uuid> = present.collect();
    // ชื่อโฟลเดอร์แต่ละชั้นของไฟล์ ไฟล์ที่มีอยู่แล้วแต่ยังไม่ได้จัดก็ลงโฟลเดอร์ด้วย
    let mut places: HashMap<String, Vec<String>> = HashMap::new();
    let mut items: Vec<(Vec<String>, Uuid)> = Vec::new();
    let mut fresh: Vec<PathBuf> = Vec::new();
    let mut already_present = 0;
    for (path, folders) in paths {
        let path = std::path::absolute(&path).unwrap_or(path);
        let key = lower(&path);
        if let Some(id) = present.get(&key) {
            items.push((folders, *id));
            already_present += 1;
        } else if let Entry::Vacant(place) = places.entry(key) {
            place.insert(folders);
            fresh.push(path);
        } else {
            already_present += 1;
        }
    }
    let total = count(fresh.len());
    let report = |done: usize| {
        // หน้าจออาจถูกปิดไปแล้ว ไม่กระทบการนำเข้า
        let _ = progress.send(ImportProgress {
            done: count(done),
            total,
        });
    };
    report(0);
    let inspected = import::inspect_all(
        tools,
        fresh,
        import::foreground_workers(),
        running.cancelled(),
        report,
    );
    let cancelled = inspected.is_none();

    let mut failures = Vec::new();
    let mut media: Vec<MediaRef> = Vec::new();
    for (path, result) in inspected.unwrap_or_default() {
        match result {
            Ok(item) => media.push(item),
            Err(e) => failures.push(ImportFailure {
                path: path.to_string_lossy().into_owned(),
                error: e.into(),
            }),
        }
    }
    let added = count(media.len());
    items.extend(media.iter().map(|m| {
        let folders = places.remove(&lower(&m.path)).unwrap_or_default();
        (folders, m.id)
    }));
    let view = state.with_session(|s| {
        if s.id != session_id {
            return Err(project_changed("session replaced during import"));
        }
        if cancelled {
            return Ok(s.view());
        }
        let file = Command::FileMedia { into, items };
        let import = Command::Batch(vec![Command::AddMedia(media), file]);
        match s.history.apply(import) {
            Ok(()) | Err(EditError::NoChange) => Ok(s.view()),
            Err(e) => Err(e.into()),
        }
    })?;
    let failed = failures.len();
    tracing::info!(added, already_present, failed, cancelled, "import finished");
    Ok(ImportReport {
        added,
        already_present,
        failures,
        cancelled,
        view,
    })
}

/// ไฟล์ทั้งหมด พร้อมชื่อโฟลเดอร์แต่ละชั้นนับจากโฟลเดอร์ที่เลือก
fn expand_folders(paths: Vec<PathBuf>, cancel: &AtomicBool) -> Reply<Vec<(PathBuf, Vec<String>)>> {
    let folders = paths.iter().any(|p| p.is_dir());
    let mut files = Vec::new();
    for path in paths {
        if path.is_dir() {
            let found = relink::files_in(&path, cancel).into_iter();
            files.extend(found.map(|file| {
                let folders = folder_names(&path, &file);
                (file, folders)
            }));
        } else {
            files.push((path, Vec::new()));
        }
    }
    if files.len() >= relink::MAX_FILES {
        return Err(UserError::logged(
            "TOO_MANY_FILES",
            "โฟลเดอร์นี้มีไฟล์สื่อมากกว่า 20,000 ไฟล์ จึงยังไม่ได้นำเข้า",
            "เลือกโฟลเดอร์ย่อยที่ต้องใช้แทน",
            format!("{} files", files.len()),
        ));
    }
    if folders && files.is_empty() && !cancel.load(Ordering::Relaxed) {
        return Err(UserError::logged(
            "EMPTY_FOLDER",
            "ไม่พบไฟล์วิดีโอ เสียง หรือภาพในโฟลเดอร์นี้",
            "เลือกโฟลเดอร์อื่น โปรแกรมค้นในโฟลเดอร์ย่อยให้แล้ว",
            "no supported files",
        ));
    }
    Ok(files)
}

fn folder_names(root: &Path, file: &Path) -> Vec<String> {
    let text = |name: &OsStr| name.to_string_lossy().into_owned();
    // ทั้งไดรฟ์ไม่มีชื่อ ใช้ตัวอักษรของไดรฟ์แทน
    let top = root.file_name().map_or_else(
        || root.to_string_lossy().trim_end_matches('\\').to_owned(),
        text,
    );
    let inner = file.strip_prefix(root).ok().and_then(Path::parent);
    let inner = inner.into_iter().flat_map(Path::iter).map(text);
    std::iter::once(top).chain(inner).collect()
}

#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct RelinkReport {
    /// ไฟล์อื่นที่จับคู่ให้เองจากตำแหน่งใหม่
    also_found: u32,
    still_missing: u32,
    /// ไฟล์ที่เลือกมีเนื้อหาไม่ตรงกับไฟล์เดิม
    different: bool,
    view: SessionView,
}

/// ให้ผู้ใช้ชี้ไฟล์หนึ่งไฟล์ แล้วหาไฟล์อื่นที่หายไปจากตำแหน่งใกล้กัน
/// คืน None เมื่อผู้ใช้กดยกเลิก
#[tauri::command]
pub async fn relink_media(
    app: AppHandle,
    window: WebviewWindow,
    id: Uuid,
) -> Reply<Option<RelinkReport>> {
    background(move || {
        let state = app.state::<AppState>();
        let tools = app.state::<Tools>();
        let tools = tools.get()?;
        let (session_id, project) = state.with_session(|s| Ok((s.id, s.history.current())))?;
        let old = find(&state, id)?;
        let name = old.path.file_name().unwrap_or_default().to_string_lossy();
        let Some(path) = dialogs::pick_replacement(&window, &name) else {
            return Ok(None);
        };
        let chosen = MediaRef {
            id,
            ..import::inspect(tools, &path)?
        };
        let different = chosen.fingerprint != old.fingerprint;
        let gone = |m: &&MediaRef| m.id != id && !m.path.is_file();
        let missing: Vec<&MediaRef> = project.media.iter().filter(gone).collect();
        let total = missing.len();
        let others = if different {
            Vec::new()
        } else {
            relink::find_moved(missing, &old.path, &chosen.path, &AtomicBool::new(false))
        };
        let also_found = others.len();
        let mut items = vec![chosen];
        items.extend(others);
        let view = state.with_session(|s| {
            if s.id != session_id {
                return Err(project_changed("session replaced during relink"));
            }
            match s.history.apply(Command::Relink(items)) {
                Ok(()) | Err(EditError::NoChange) => Ok(s.view()),
                Err(e) => Err(e.into()),
            }
        })?;
        tracing::info!(also_found, total, different, "relinked");
        Ok(Some(RelinkReport {
            also_found: count(also_found),
            still_missing: count(total - also_found),
            different,
            view,
        }))
    })
    .await
}

fn project_changed(detail: &str) -> UserError {
    UserError::logged(
        "PROJECT_CHANGED",
        "ทำไม่สำเร็จ เพราะเปลี่ยนโปรเจกต์ระหว่างทำงาน",
        "ลองอีกครั้งในโปรเจกต์ที่ต้องการ",
        detail,
    )
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

#[tauri::command]
pub async fn remove_media(
    state: State<'_, AppState>,
    media: Vec<Uuid>,
    folders: Vec<Uuid>,
) -> Reply<SessionView> {
    state.with_session(|s| {
        s.history.apply(Command::RemoveItems { media, folders })?;
        Ok(s.view())
    })
}

/// ไฟล์ที่ไม่อยู่ที่เดิมแล้ว ตรวจแยกจากคำสั่งอื่นเพราะไดรฟ์เครือข่ายอาจตอบช้า
#[tauri::command]
pub async fn missing_media(app: AppHandle) -> Reply<Vec<String>> {
    background(move || {
        let state = app.state::<AppState>();
        let project = state.with_session(|s| Ok(s.history.current()))?;
        let missing = project.media.iter().filter(|m| !m.path.is_file());
        Ok(missing.map(|m| m.id.to_string()).collect())
    })
    .await
}

/// ไฟล์ใน Smart Bin หรือในโปรเจกต์
pub fn find_anywhere(state: &AppState, id: Uuid) -> Reply<MediaRef> {
    match state.library.find(id) {
        Some(media) => Ok(media),
        None => find(state, id),
    }
}

fn find(state: &AppState, id: Uuid) -> Reply<MediaRef> {
    state.with_session(|s| {
        let project = s.history.current();
        let media = project.find_media(id).cloned();
        media.ok_or_else(|| EditError::UnknownMedia(id).into())
    })
}

/// คืนภาพ JPEG
#[tauri::command]
pub async fn media_thumbnail(app: AppHandle, id: Uuid) -> Reply<Response> {
    let state = app.state::<AppState>();
    let media = find_anywhere(&state, id)?;
    let _permit = state
        .thumbnail_jobs
        .acquire()
        .await
        .map_err(UserError::internal)?;
    let tools = app.state::<Tools>().get()?.clone();
    let cache = state.cache.clone();
    background(move || {
        let bytes = thumbnail::load_or_create(&tools, &media, &cache.thumbnails)?;
        Ok(Response::new(bytes))
    })
    .await
}

#[tauri::command]
pub async fn reveal_media(state: State<'_, AppState>, id: Uuid) -> Reply<()> {
    use std::os::windows::process::CommandExt;
    let path = find_anywhere(&state, id)?.path;
    if !path.is_file() {
        return Err(MediaError::FileMissing(path).into());
    }
    // ชื่อไฟล์ใน Windows มีเครื่องหมาย " ไม่ได้ จึงครอบแบบนี้ได้อย่างปลอดภัย
    std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn()
        .map_err(UserError::internal)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_follow_the_disk() {
        let names = |root: &str, file: &str| folder_names(Path::new(root), Path::new(file));
        assert_eq!(names(r"C:\งาน\ทริป", r"C:\งาน\ทริป\a.mp4"), ["ทริป"]);
        assert_eq!(
            names(r"C:\งาน\ทริป", r"C:\งาน\ทริป\วัน 1\เช้า\a.mp4"),
            ["ทริป", "วัน 1", "เช้า"]
        );
        assert_eq!(names(r"D:\", r"D:\DCIM\a.mp4"), ["D:", "DCIM"]);
    }
}
