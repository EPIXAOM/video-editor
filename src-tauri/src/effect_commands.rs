//! รายการ Effect และ Transition สำหรับหน้าจอ และการจัดการ Preset
//! หน้าจอสร้างช่องปรับค่าจากคำอธิบายเดียวกับที่ Rust ใช้ตรวจค่า

use crate::diagnostics::background;
use crate::dialogs;
use crate::error::UserError;
use crate::state::{AppState, lock};
use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use ts_rs::TS;
use uuid::Uuid;
use ve_core::effect::{self, EffectKind, EffectSpec, ParamSpec};
use ve_core::motion::Motion;
use ve_core::timeline::ClipId;
use ve_core::transition::{self, TransitionSpec};
use ve_storage::preset::{EXTENSION, EffectPreset};

type Reply<T> = Result<T, UserError>;

const FILES: (&str, &str) = ("Preset ของ Effect", EXTENSION);

#[derive(Serialize, TS)]
#[ts(export)]
pub struct EffectCatalog {
    effects: Vec<EffectSpec>,
    intensity: ParamSpec,
    transitions: Vec<TransitionSpec>,
}

#[tauri::command]
pub fn effect_catalog() -> EffectCatalog {
    EffectCatalog {
        effects: effect::catalog(),
        intensity: effect::intensity_spec(),
        transitions: transition::catalog(),
    }
}

#[tauri::command]
pub async fn effect_presets(state: State<'_, AppState>) -> Reply<Vec<EffectPreset>> {
    Ok(lock(&state.database).presets()?)
}

/// เก็บ Effect ทุกตัวและการเคลื่อนไหวของภาพพร้อมค่าทั้งหมด หรือเฉพาะ Color ถ้า `color_only`
#[tauri::command]
pub async fn save_preset(
    state: State<'_, AppState>,
    clip: ClipId,
    name: String,
    color_only: bool,
) -> Reply<EffectPreset> {
    let project = state.with_session(|s| Ok(s.history.current()))?;
    let clip = project
        .find_clip(clip)
        .ok_or(ve_core::EditError::UnknownClip(clip))?;
    let mut effects = clip.effects.clone();
    effects.retain(|e| !color_only || e.kind == EffectKind::Grade);
    let motion = (!color_only).then(|| Motion::of(clip, &project.settings));
    Ok(lock(&state.database).add_preset(&name, &effects, motion.as_ref())?)
}

#[tauri::command]
pub async fn rename_preset(state: State<'_, AppState>, id: Uuid, name: String) -> Reply<()> {
    Ok(lock(&state.database).rename_preset(id, &name)?)
}

#[tauri::command]
pub async fn duplicate_preset(state: State<'_, AppState>, id: Uuid) -> Reply<EffectPreset> {
    Ok(lock(&state.database).duplicate_preset(id)?)
}

#[tauri::command]
pub async fn delete_preset(state: State<'_, AppState>, id: Uuid) -> Reply<()> {
    Ok(lock(&state.database).delete_preset(id)?)
}

/// ถามที่เก็บไฟล์ Preset และเติมนามสกุลให้ถ้าไม่มี
pub fn preset_target(
    window: &WebviewWindow,
    name: &str,
    kind: (&str, &str),
) -> Option<std::path::PathBuf> {
    // อักขระที่ Windows ไม่ให้ใช้ในชื่อไฟล์
    let name = name.replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "_");
    let path = dialogs::pick_preset_path(window, &name, kind)?;
    let extension = path.extension();
    if extension.is_some_and(|e| e.eq_ignore_ascii_case(kind.1)) {
        return Some(path);
    }
    let mut with_extension = path.into_os_string();
    with_extension.push(format!(".{}", kind.1));
    Some(with_extension.into())
}

/// คืนตำแหน่งไฟล์ None เมื่อผู้ใช้กดยกเลิก
#[tauri::command]
pub async fn export_preset(
    app: AppHandle,
    window: WebviewWindow,
    id: Uuid,
) -> Reply<Option<String>> {
    background(move || {
        let state = app.state::<AppState>();
        let name = lock(&state.database).preset_name(id)?;
        let Some(path) = preset_target(&window, &name, FILES) else {
            return Ok(None);
        };
        lock(&state.database).export_preset(id, &path)?;
        Ok(Some(path.to_string_lossy().into_owned()))
    })
    .await
}

/// None เมื่อผู้ใช้กดยกเลิก
#[tauri::command]
pub async fn import_preset(app: AppHandle, window: WebviewWindow) -> Reply<Option<EffectPreset>> {
    background(move || {
        let Some(path) = dialogs::pick_preset(&window, FILES) else {
            return Ok(None);
        };
        let state = app.state::<AppState>();
        let preset = lock(&state.database).import_preset(&path)?;
        Ok(Some(preset))
    })
    .await
}
