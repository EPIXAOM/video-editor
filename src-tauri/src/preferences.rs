//! ค่าของโปรแกรมในเครื่องนี้ และไฟล์ที่โปรแกรมสร้างไว้ใช้ซ้ำ

use crate::Tools;
use crate::diagnostics::background;
use crate::error::UserError;
use crate::media_commands::find_anywhere;
use crate::state::{AppState, lock};
use crate::voice_commands::VoiceSettings;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use tauri::ipc::{Channel, Response};
use tauri::{AppHandle, Manager, State};
use ts_rs::TS;
use uuid::Uuid;
use ve_media::decode::PreviewQuality;
use ve_media::proxy::{ProxyEvent, ProxyStatus};
use ve_media::waveform;
use ve_playback::PreviewSource;
use ve_storage::database::Database;

type Reply<T> = Result<T, UserError>;

const KEY: &str = "preferences";
const GIGABYTE: u64 = 1_000_000_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferences {
    pub quality: PreviewQuality,
    /// ใช้ Proxy ที่มีอยู่แทนต้นฉบับใน Preview
    pub use_proxy: bool,
    /// สร้าง Proxy ของวิดีโอที่ใหญ่กว่า Full HD ให้เอง
    pub auto_proxy: bool,
    pub cache_gigabytes: u32,
    /// ความยาวของภาพนิ่งที่แทรกด้วย Freeze Frame เป็นวินาที
    pub freeze_seconds: u32,
    /// คีย์ลัดที่ผู้ใช้เปลี่ยนจากค่าเริ่มต้น ตามชื่อคำสั่ง null คือไม่ใช้คีย์
    pub shortcuts: BTreeMap<String, Option<Shortcut>>,
    pub voice: VoiceSettings,
    /// โฟลเดอร์ใน Smart Bin ที่ปักไว้บนแถบไฟล์
    pub bin_pins: Vec<BinPin>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct BinPin {
    /// id ของ Smart Bin
    pub bin: String,
    /// ตำแหน่งของโฟลเดอร์เป็นตัวพิมพ์เล็ก null คือตัว Smart Bin เอง
    pub folder: Option<String>,
    pub name: String,
}

/// ใช้ `KeyboardEvent.code` จึงทำงานแม้คีย์บอร์ดเป็นภาษาไทย
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct Shortcut {
    pub code: String,
    pub ctrl: bool,
    pub shift: bool,
}

const MAX_SHORTCUTS: usize = 500;
const MAX_NAME: usize = 64;
const MAX_PINS: usize = 200;
/// ตำแหน่งที่ยาวที่สุดของ Windows ภาษาไทยใช้ 3 byte ต่อตัว
const MAX_PATH: usize = 32_767 * 3;

impl Default for Preferences {
    fn default() -> Self {
        Self {
            quality: PreviewQuality::Half,
            use_proxy: true,
            auto_proxy: true,
            cache_gigabytes: 20,
            freeze_seconds: 2,
            shortcuts: BTreeMap::new(),
            voice: VoiceSettings::default(),
            bin_pins: Vec::new(),
        }
    }
}

impl Preferences {
    /// ค่าที่อ่านไม่ได้ เช่นจากเวอร์ชันอื่น ใช้ค่าเริ่มต้นแทน
    pub fn load(database: &Database) -> Self {
        let saved = database.setting(KEY).unwrap_or_else(|e| {
            tracing::warn!("cannot read preferences: {e}");
            None
        });
        let parsed = saved.and_then(|text| serde_json::from_str::<Self>(&text).ok());
        parsed.unwrap_or_default().checked()
    }

    fn checked(mut self) -> Self {
        self.cache_gigabytes = self.cache_gigabytes.clamp(1, 1000);
        self.freeze_seconds = self.freeze_seconds.clamp(1, 60);
        self.voice = self.voice.checked();
        // ค่าจากไฟล์ที่เสียหรือแก้มือ ไม่ให้ใหญ่เกินไป ชื่อคำสั่งที่ไม่รู้จักหน้าจอจะไม่ใช้เอง
        let fits = |name: &String, key: &Option<Shortcut>| {
            name.len() <= MAX_NAME
                && key
                    .as_ref()
                    .is_none_or(|k| !k.code.is_empty() && k.code.len() <= MAX_NAME)
        };
        self.shortcuts.retain(|name, key| fits(name, key));
        self.bin_pins.retain(|p| {
            let path = p.folder.as_ref().map_or(0, String::len);
            p.bin.len() <= MAX_NAME && !p.name.is_empty() && p.name.len().max(path) <= MAX_PATH
        });
        self.bin_pins.truncate(MAX_PINS);
        while self.shortcuts.len() > MAX_SHORTCUTS {
            self.shortcuts.pop_last();
        }
        self
    }

    pub fn cache_bytes(&self) -> u64 {
        u64::from(self.cache_gigabytes) * GIGABYTE
    }
}

impl AppState {
    pub fn apply_preferences(&self) {
        let chosen = lock(&self.preferences).clone();
        self.player.set_preview(PreviewSource {
            quality: chosen.quality,
            proxies: chosen.use_proxy.then(|| self.cache.proxies.clone()),
        });
        self.cache.set_limit(chosen.cache_bytes());
        self.suggest_proxies();
    }

    pub fn suggest_proxies(&self) {
        if lock(&self.preferences).auto_proxy
            && let Some(project) = self.project()
        {
            self.proxies.suggest(&project.media);
        }
    }
}

#[tauri::command]
pub async fn preferences(state: State<'_, AppState>) -> Reply<Preferences> {
    Ok(lock(&state.preferences).clone())
}

#[tauri::command]
pub async fn set_preferences(app: AppHandle, preferences: Preferences) -> Reply<Preferences> {
    background(move || {
        let state = app.state::<AppState>();
        let new = preferences.checked();
        let text = serde_json::to_string(&new).map_err(UserError::internal)?;
        lock(&state.database).set_setting(KEY, &text)?;
        let smaller = {
            let mut current = lock(&state.preferences);
            let old = std::mem::replace(&mut *current, new.clone());
            new.cache_gigabytes < old.cache_gigabytes
        };
        state.apply_preferences();
        if smaller {
            state.cache.trim(None);
            state.proxies.refresh();
        }
        Ok(new)
    })
    .await
}

/// ขนาดเป็น byte
#[tauri::command]
pub async fn cache_size(app: AppHandle) -> Reply<u64> {
    background(move || Ok(app.state::<AppState>().cache.used_bytes())).await
}

#[tauri::command]
pub async fn clear_cache(app: AppHandle) -> Reply<u64> {
    background(move || {
        let state = app.state::<AppState>();
        state.cache.clear();
        state.proxies.refresh();
        Ok(state.cache.used_bytes())
    })
    .await
}

#[derive(Clone, Serialize, TS)]
#[ts(export)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ProxyMessage {
    Status { status: ProxyStatus },
    Problem { error: UserError },
}

#[tauri::command]
pub fn proxy_attach(state: State<'_, AppState>, channel: Channel<ProxyMessage>) {
    state.proxies.attach(Box::new(move |event| {
        // ส่งไม่ได้เมื่อหน้าจอกำลังปิดหรือโหลดใหม่
        let _ = channel.send(match event {
            ProxyEvent::Status(status) => ProxyMessage::Status { status },
            ProxyEvent::Failed(e) => ProxyMessage::Problem {
                error: UserError::media(&e),
            },
        });
    }));
}

/// คืนจำนวนไฟล์ที่เข้าคิว ไฟล์ที่เล็กอยู่แล้วหรือมี Proxy แล้วจะถูกข้าม
#[tauri::command]
pub async fn make_proxies(state: State<'_, AppState>, ids: Vec<Uuid>) -> Reply<usize> {
    state.with_session(|s| {
        let project = s.history.current();
        let media: Vec<_> = ids
            .iter()
            .filter_map(|id| project.find_media(*id).cloned())
            .collect();
        Ok(state.proxies.request(&media))
    })
}

#[tauri::command]
pub async fn cancel_proxies(state: State<'_, AppState>) -> Reply<()> {
    state.proxies.cancel();
    Ok(())
}

/// ค่าความดังหนึ่ง byte ต่อ 10 ms
#[tauri::command]
pub async fn media_waveform(app: AppHandle, id: Uuid, sound: u32) -> Reply<Response> {
    let state = app.state::<AppState>();
    let media = find_anywhere(&state, id)?;
    let _permit = state
        .waveform_jobs
        .acquire()
        .await
        .map_err(UserError::internal)?;
    let tools = app.state::<Tools>().get()?.clone();
    let cache = state.cache.clone();
    background(move || {
        let peaks = waveform::load_or_create(&tools, &media, sound, &cache.waveforms)?;
        Ok(Response::new(peaks))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_or_partial_preferences_use_defaults() {
        let db = Database::in_memory().unwrap();
        assert_eq!(Preferences::load(&db), Preferences::default());
        db.set_setting(KEY, r#"{"useProxy":false,"cacheGigabytes":0,"later":1}"#)
            .unwrap();
        let loaded = Preferences::load(&db);
        assert!(!loaded.use_proxy && loaded.auto_proxy);
        assert_eq!(loaded.cache_gigabytes, 1);
        db.set_setting(KEY, r#"{"quality":"eighth"}"#).unwrap();
        assert_eq!(Preferences::load(&db), Preferences::default());
    }

    #[test]
    fn pins_are_kept_and_broken_ones_dropped() {
        let db = Database::in_memory().unwrap();
        let text = r#"{"binPins":[{"bin":"a","folder":null,"name":"กล้อง"},{"bin":"a","folder":"c:\\x","name":""}]}"#;
        db.set_setting(KEY, text).unwrap();
        let pins = Preferences::load(&db).bin_pins;
        assert_eq!(pins.len(), 1);
        assert_eq!((pins[0].name.as_str(), &pins[0].folder), ("กล้อง", &None));
    }

    #[test]
    fn shortcuts_are_kept_and_broken_ones_dropped() {
        let db = Database::in_memory().unwrap();
        let long = "x".repeat(MAX_NAME + 1);
        let text = format!(
            r#"{{"shortcuts":{{"split":{{"code":"KeyK","ctrl":false,"shift":true}},"play":null,"bad":{{"code":"","ctrl":false,"shift":false}},"{long}":null}}}}"#
        );
        db.set_setting(KEY, &text).unwrap();
        let loaded = Preferences::load(&db);
        let names: Vec<&str> = loaded.shortcuts.keys().map(String::as_str).collect();
        assert_eq!(names, ["play", "split"]);
        assert_eq!(loaded.shortcuts["play"], None);
        assert!(
            loaded.shortcuts["split"]
                .as_ref()
                .is_some_and(|k| k.shift && k.code == "KeyK")
        );
    }
}
