//! จัดการเสียงที่อัดและภาพนิ่งที่โปรแกรมสร้างไว้ การลบย้ายไป Recycle Bin เท่านั้น

use crate::diagnostics::background;
use crate::error::UserError;
use crate::project_commands::{stem, to_ms};
use crate::state::{AppState, SessionView, lock};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::ipc::Response;
use tauri::{AppHandle, Manager};
use ts_rs::TS;
use ve_core::{Command, Project};
use ve_storage::assets::{self, AssetKind, Assets, Use};
use ve_storage::recycle::{RecycleError, recycle};

type Reply<T> = Result<T, UserError>;

#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct AssetFile {
    path: String,
    kind: AssetKind,
    #[ts(type = "number")]
    size_bytes: u64,
    #[ts(type = "number")]
    modified_at: i64,
    /// ชื่อโปรเจกต์ที่ไฟล์นี้อยู่ข้าง ๆ null คือสร้างก่อนบันทึกโปรเจกต์ครั้งแรก
    owner: Option<String>,
    owner_missing: bool,
    used: Vec<Use>,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct AssetList {
    files: Vec<AssetFile>,
    /// ชื่อโปรเจกต์ที่อ่านไม่ได้ จึงไม่รู้ว่าใช้ไฟล์ไหน
    unread: Vec<String>,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct RecycleFailure {
    path: String,
    reason: String,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct RecycleReport {
    moved: u32,
    failed: Vec<RecycleFailure>,
    /// null เมื่อไม่ได้เปิดโปรเจกต์
    view: Option<SessionView>,
}

fn find(app: &AppHandle) -> Reply<Assets> {
    let state = app.state::<AppState>();
    let mut known = lock(&state.database).known_projects()?;
    let mut open: Vec<(String, Arc<Project>)> = Vec::new();
    let mut current = None;
    if let Ok((id, path, project)) =
        state.with_session(|s| Ok((s.id, s.path.clone(), s.history.current())))
    {
        current = Some(id);
        let name = path.as_deref().map_or_else(|| project.name.clone(), stem);
        open.push((name, project));
        known.extend(path);
    }
    // งานที่รอกู้คืนก็ยังต้องใช้ไฟล์ของมัน
    let waiting = state.recovery.list()?.into_iter();
    for s in waiting.filter(|s| Some(s.id) != current) {
        let name = s.original.as_deref().map_or(s.project.name.clone(), stem);
        open.push((name, Arc::new(s.project)));
        known.extend(s.original);
    }
    let open: Vec<_> = open.iter().map(|(n, p)| (n.clone(), p.as_ref())).collect();
    let folder = crate::data_dir(app).map_err(UserError::internal)?;
    Ok(assets::find(&folder, &known, &open))
}

#[tauri::command]
pub async fn project_assets(app: AppHandle) -> Reply<AssetList> {
    background(move || {
        let found = find(&app)?;
        let file = |a: assets::Asset| AssetFile {
            path: a.path.to_string_lossy().into_owned(),
            kind: a.kind,
            size_bytes: a.size,
            modified_at: to_ms(a.modified),
            owner_missing: a.owner.as_ref().is_some_and(|p| !p.is_file()),
            owner: a.owner.as_deref().map(stem),
            used: a.used,
        };
        Ok(AssetList {
            files: found.files.into_iter().map(file).collect(),
            unread: found.unread.iter().map(|p| stem(p)).collect(),
        })
    })
    .await
}

/// เนื้อไฟล์สำหรับฟังหรือดูก่อนตัดสินใจ
#[tauri::command]
pub async fn asset_content(path: PathBuf) -> Reply<Response> {
    background(move || {
        if AssetKind::of(&path).is_none() {
            return Err(UserError::internal("not a file made by the program"));
        }
        let bytes = std::fs::read(&path).map_err(|e| {
            UserError::logged(
                "ASSET_READ",
                "เปิดไฟล์นี้ไม่ได้",
                "ไฟล์อาจถูกย้ายหรือลบไปแล้ว",
                format!("{}: {e}", path.display()),
            )
        })?;
        Ok(Response::new(bytes))
    })
    .await
}

#[tauri::command]
pub async fn recycle_assets(app: AppHandle, paths: Vec<PathBuf>) -> Reply<RecycleReport> {
    background(move || {
        let state = app.state::<AppState>();
        // จองไว้จนลบเสร็จ การส่งออกจึงไม่เริ่มขณะไฟล์กำลังหาย
        let _export = state.export.start().ok_or_else(|| {
            UserError::logged(
                "EXPORT_RUNNING",
                "ยังลบไม่ได้ เพราะกำลังส่งออกวิดีโอ",
                "รอให้ส่งออกเสร็จก่อน",
                "recycle during export",
            )
        })?;
        // ลบได้เฉพาะไฟล์ที่อยู่ในรายการ ไม่เชื่อตำแหน่งที่หน้าจอส่งมา
        let known: HashMap<String, PathBuf> = find(&app)?
            .files
            .into_iter()
            .map(|f| (assets::key(&f.path), f.path))
            .collect();
        let mut moved = HashSet::new();
        let mut failed = Vec::new();
        for wanted in paths {
            let key = assets::key(&wanted);
            let result = match known.get(&key) {
                Some(path) => recycle(path).map(|_| ()),
                None => Err(RecycleError::Failed("not in the list any more".into())),
            };
            match result {
                Ok(()) => {
                    moved.insert(key);
                }
                Err(e) => {
                    tracing::warn!("{}: {e}", wanted.display());
                    let reason = match e {
                        RecycleError::NoBin => "ไดรฟ์นี้ไม่มี Recycle Bin จึงไม่ลบให้",
                        RecycleError::Failed(_) => "ไฟล์ถูกใช้อยู่ หรือไม่มีสิทธิ์ลบ",
                    };
                    failed.push(RecycleFailure {
                        path: wanted.to_string_lossy().into_owned(),
                        reason: reason.into(),
                    });
                }
            }
        }
        tracing::info!(
            moved = moved.len(),
            failed = failed.len(),
            "recycled assets"
        );
        Ok(RecycleReport {
            moved: u32::try_from(moved.len()).unwrap_or(u32::MAX),
            failed,
            view: forget(&state, &moved),
        })
    })
    .await
}

/// นำไฟล์ที่ไม่มีคลิปใช้ออกจากรายการของงานที่เปิดอยู่ จะได้ไม่ขึ้นว่าหาไฟล์ไม่พบ
fn forget(state: &AppState, moved: &HashSet<String>) -> Option<SessionView> {
    let removed = state.with_session(|s| {
        let project = s.history.current();
        let clips = project.tracks.iter().flat_map(|t| &t.clips);
        let placed: HashSet<_> = clips.map(|c| c.media_id).collect();
        let gone = project
            .media
            .iter()
            .filter(|m| !placed.contains(&m.id) && moved.contains(&assets::key(&m.path)));
        let gone: Vec<_> = gone.map(|m| m.id).collect();
        if !gone.is_empty() {
            s.history.apply(Command::RemoveMedia(gone))?;
        }
        Ok(s.view())
    });
    removed.ok()
}
