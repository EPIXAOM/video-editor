//! ฟอนต์ในเครื่อง ขนาดของข้อความ และแบบข้อความ

use crate::error::UserError;
use crate::state::{AppState, lock};
use serde::Serialize;
use tauri::State;
use ts_rs::TS;
use uuid::Uuid;
use ve_core::EditError;
use ve_core::text::{Text, TitlePreset, title_presets};
use ve_core::timeline::ClipId;
use ve_core::transform::ParamKind;
use ve_text::{FontFamily, TextBox};

type Reply<T> = Result<T, UserError>;

/// แบบข้อความที่ปรับขนาดให้เข้ากับโปรเจกต์ที่เปิดอยู่แล้ว
#[derive(Serialize, TS)]
#[ts(export)]
pub struct Title {
    /// `null` คือแบบที่มากับโปรแกรม ลบหรือเปลี่ยนชื่อไม่ได้
    #[ts(type = "string | null")]
    id: Option<Uuid>,
    name: String,
    text: Text,
    x: f64,
    y: f64,
}

#[tauri::command]
pub async fn titles(state: State<'_, AppState>) -> Reply<Vec<Title>> {
    let settings = state.with_session(|s| Ok(s.history.current().settings.clone()))?;
    let built_in = title_presets().into_iter().map(|t| (None, t));
    let own = lock(&state.database).text_presets()?;
    let own = own.into_iter().map(|(id, t)| (Some(id), t));
    let fit = |(id, preset): (Option<Uuid>, TitlePreset)| {
        let (text, x, y) = preset.fitted(settings.width, settings.height);
        Title {
            id,
            name: preset.name,
            text,
            x,
            y,
        }
    };
    Ok(built_in.chain(own).map(fit).collect())
}

/// เก็บข้อความ รูปแบบ และตำแหน่งของคลิป ถ้าตำแหน่งมี Keyframe ใช้ค่าที่ต้นคลิป
#[tauri::command]
pub async fn save_title(state: State<'_, AppState>, clip: ClipId, name: String) -> Reply<String> {
    let project = state.with_session(|s| Ok(s.history.current()))?;
    let clip = project
        .find_clip(clip)
        .ok_or(EditError::UnknownClip(clip))?;
    let text = clip.text.as_deref().ok_or(EditError::NotText(clip.id))?;
    let at = |kind| clip.transform.param(kind).at(0);
    let title = TitlePreset {
        name,
        text: text.clone(),
        x: at(ParamKind::X),
        y: at(ParamKind::Y),
        width: project.settings.width,
        height: project.settings.height,
    };
    Ok(lock(&state.database).add_text_preset(&title)?)
}

#[tauri::command]
pub async fn rename_title(state: State<'_, AppState>, id: Uuid, name: String) -> Reply<()> {
    Ok(lock(&state.database).rename_text_preset(id, &name)?)
}

#[tauri::command]
pub async fn delete_title(state: State<'_, AppState>, id: Uuid) -> Reply<()> {
    Ok(lock(&state.database).delete_text_preset(id)?)
}

#[tauri::command]
pub async fn font_families() -> Reply<Vec<FontFamily>> {
    ve_text::font_families().map_err(UserError::internal)
}

/// ฟอนต์ที่โปรเจกต์ใช้แต่ไม่มีในเครื่อง ข้อความเหล่านั้นวาดด้วยฟอนต์สำรอง
#[tauri::command]
pub async fn missing_fonts(state: State<'_, AppState>) -> Reply<Vec<String>> {
    let project = state.with_session(|s| Ok(s.history.current()))?;
    let clips = project.tracks.iter().flat_map(|t| &t.clips);
    let fonts = clips.filter_map(|c| c.text.as_ref().map(|t| t.font.as_str()));
    ve_text::missing_fonts(fonts).map_err(UserError::internal)
}

/// กรอบของข้อความบนภาพของโปรเจกต์ที่เปิดอยู่
#[tauri::command]
pub async fn measure_text(state: State<'_, AppState>, text: Text) -> Reply<TextBox> {
    let settings = state.with_session(|s| Ok(s.history.current().settings.clone()))?;
    ve_text::measure(&text, settings.width, settings.height).map_err(UserError::internal)
}
