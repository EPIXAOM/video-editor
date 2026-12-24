//! รายการ Filter เสียง ชุดสำเร็จรูป และ Preset ของผู้ใช้

use crate::error::UserError;
use crate::state::{AppState, lock};
use serde::Serialize;
use tauri::State;
use ts_rs::TS;
use uuid::Uuid;
use ve_core::audio::{self, ChainPreset, Filter, FilterSpec};
use ve_core::timeline::TrackId;
use ve_storage::audio_preset::AudioPreset;

type Reply<T> = Result<T, UserError>;

#[derive(Serialize, TS)]
#[ts(export)]
pub struct AudioCatalog {
    filters: Vec<FilterSpec>,
    presets: Vec<ChainPreset>,
}

#[tauri::command]
pub fn audio_catalog() -> AudioCatalog {
    AudioCatalog {
        filters: audio::catalog(),
        presets: audio::chain_presets(),
    }
}

#[tauri::command]
pub async fn audio_presets(state: State<'_, AppState>) -> Reply<Vec<AudioPreset>> {
    Ok(lock(&state.database).audio_presets()?)
}

/// เก็บ Filter ทุกตัวของ track พร้อมค่าและลำดับ `track` ว่างคือ Master
#[tauri::command]
pub async fn save_audio_preset(
    state: State<'_, AppState>,
    track: Option<TrackId>,
    name: String,
) -> Reply<AudioPreset> {
    let project = state.with_session(|s| Ok(s.history.current()))?;
    let filters = match track {
        Some(id) => {
            let track = project.find_track(id);
            &track.ok_or(ve_core::EditError::UnknownTrack(id))?.filters
        }
        None => &project.master.filters,
    };
    Ok(lock(&state.database).add_audio_preset(&name, filters)?)
}

#[tauri::command]
pub async fn rename_audio_preset(state: State<'_, AppState>, id: Uuid, name: String) -> Reply<()> {
    Ok(lock(&state.database).rename_audio_preset(id, &name)?)
}

#[tauri::command]
pub async fn delete_audio_preset(state: State<'_, AppState>, id: Uuid) -> Reply<()> {
    Ok(lock(&state.database).delete_audio_preset(id)?)
}

/// ผลของ Equalizer, High Pass หรือ Low Pass เป็น dB ที่แต่ละความถี่ ใช้วาดกราฟ
#[tauri::command]
pub fn filter_response(filter: Filter, sample_rate: u32, frequencies: Vec<f64>) -> Vec<f64> {
    ve_audio::response(&filter, sample_rate, &frequencies)
}
