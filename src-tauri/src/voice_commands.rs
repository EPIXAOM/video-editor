//! อัดเสียงพากย์จากไมค์แล้ววางลง Timeline ให้ตรงกับภาพที่เล่นตอนอัด
//!
//! ไฟล์ที่เก็บคือเสียงดิบ Filter ที่ตั้งไว้อยู่บน track จึงปรับหรือปิดทีหลังได้

use crate::Tools;
use crate::diagnostics::background;
use crate::error::UserError;
use crate::freeze_commands::assets_folder;
use crate::state::{AppState, SessionView, lock};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State};
use ts_rs::TS;
use uuid::Uuid;
use ve_core::audio::{Filter, filters_ok};
use ve_core::media::MediaRef;
use ve_core::timeline::{Frame, TrackId};
use ve_core::{Command, Ticks, TimelineCommand};
use ve_media::import;
use ve_playback::PlaybackError;
use ve_playback::microphone::{self, Mic};
use ve_storage::assets::AssetKind;

type Reply<T> = Result<T, UserError>;

const MAX_DELAY_MS: u32 = 500;
const MAX_COUNTDOWN: u32 = 10;

/// ค่าของการอัดเสียงในเครื่องนี้
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct VoiceSettings {
    /// null คือไมค์เริ่มต้นของ Windows
    pub device: Option<String>,
    /// ใส่ให้ track เสียงพากย์ที่สร้างใหม่
    pub filters: Vec<Filter>,
    /// เลื่อนเสียงที่อัดให้เร็วขึ้น สำหรับไมค์ที่ส่งเสียงช้า เช่น Bluetooth
    pub delay_ms: u32,
    /// นับถอยหลังกี่วินาทีก่อนเริ่มอัด
    pub countdown: u32,
    /// ปิดเสียงของ Timeline ระหว่างอัด สำหรับคนที่ไม่ใส่หูฟัง
    pub mute_project: bool,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            device: None,
            filters: Vec::new(),
            delay_ms: 0,
            countdown: 3,
            mute_project: false,
        }
    }
}

impl VoiceSettings {
    pub fn checked(mut self) -> Self {
        self.delay_ms = self.delay_ms.min(MAX_DELAY_MS);
        self.countdown = self.countdown.min(MAX_COUNTDOWN);
        if !filters_ok(&self.filters) {
            self.filters.clear();
        }
        self
    }
}

/// ไมค์ที่เปิดอยู่ และการอัดที่กำลังทำ
pub struct Voice {
    mic: Mic,
    take: Option<Take>,
}

struct Take {
    raw: PathBuf,
    session: Uuid,
    pressed: Instant,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct MicrophoneInfo {
    id: String,
    name: String,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct VoiceStatus {
    /// ยอดคลื่นตั้งแต่ครั้งก่อนที่ถาม 1.0 คือเต็มที่
    level: f32,
    /// ไมค์ถูกถอดหรือปิด
    lost: bool,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct VoiceTake {
    view: SessionView,
    seconds: f64,
    /// วินาทีของเสียงที่หายไปเพราะเครื่องเขียนไม่ทัน
    dropped: f64,
}

fn explain(e: &PlaybackError) -> UserError {
    match e {
        PlaybackError::NoMicrophone => UserError::logged(
            "NO_MICROPHONE",
            "ไม่พบไมค์",
            "เสียบไมค์แล้วเลือกใหม่ หรือตรวจในตั้งค่าเสียงของ Windows",
            e,
        ),
        PlaybackError::MicrophoneDenied(_) => UserError::logged(
            "MICROPHONE_DENIED",
            "Windows ไม่อนุญาตให้ใช้ไมค์",
            "เปิด ตั้งค่า Windows > ความเป็นส่วนตัวและความปลอดภัย > ไมโครโฟน แล้วอนุญาตแอปเดสก์ท็อป",
            e,
        ),
        _ => UserError::logged(
            "MICROPHONE",
            "เปิดไมค์ไม่ได้",
            "ปิดโปรแกรมอื่นที่ใช้ไมค์อยู่ หรือเลือกไมค์ตัวอื่น",
            e,
        ),
    }
}

fn file_problem(e: &std::io::Error) -> UserError {
    UserError::logged(
        "VOICE_FILE",
        "บันทึกเสียงที่อัดลงดิสก์ไม่ได้",
        "ตรวจว่าดิสก์ยังมีที่ว่างและมีสิทธิ์เขียนในโฟลเดอร์ของโปรเจกต์",
        e,
    )
}

fn not_open() -> UserError {
    UserError::logged(
        "VOICE_CLOSED",
        "ไมค์ถูกปิดไปแล้ว",
        "เปิดหน้าต่างอัดเสียงใหม่อีกครั้ง",
        "no open microphone",
    )
}

/// UI test ใช้เสียงสังเคราะห์แทนไมค์จริง มีเฉพาะ debug build
fn test_microphone() -> bool {
    cfg!(debug_assertions) && std::env::var_os("VE_TEST_MIC").is_some()
}

/// ตัวเริ่มต้นของ Windows อยู่แรก
#[tauri::command]
pub async fn microphones() -> Reply<Vec<MicrophoneInfo>> {
    if test_microphone() {
        return Ok(vec![MicrophoneInfo {
            id: "test".into(),
            name: "ไมค์ทดสอบ".into(),
        }]);
    }
    background(|| {
        let all = microphone::microphones().map_err(|e| explain(&e))?;
        let info = |m: microphone::Microphone| MicrophoneInfo {
            id: m.id,
            name: m.name,
        };
        Ok(all.into_iter().map(info).collect())
    })
    .await
}

/// เสียงดิบระหว่างอัด ลบเมื่อวางลง Timeline แล้ว
fn raw_folder(app: &AppHandle) -> Reply<PathBuf> {
    let folder = crate::data_dir(app)
        .map_err(UserError::internal)?
        .join("voice-recording");
    std::fs::create_dir_all(&folder).map_err(|e| file_problem(&e))?;
    Ok(folder)
}

/// เปิดไมค์ไว้วัดระดับเสียง ยังไม่เก็บอะไร
#[tauri::command]
pub async fn voice_open(app: AppHandle, device: Option<String>) -> Reply<()> {
    background(move || {
        let state = app.state::<AppState>();
        close(&state);
        // เหลือค้างจากครั้งที่โปรแกรมปิดกลางคัน เวลาเริ่มหายไปแล้วจึงใช้ต่อไม่ได้
        for old in std::fs::read_dir(raw_folder(&app)?)
            .into_iter()
            .flatten()
            .flatten()
        {
            if old.path().extension().is_some_and(|e| e == "f32") {
                let _ = std::fs::remove_file(old.path());
            }
        }
        let mic = if test_microphone() {
            Mic::tone(440.0)
        } else {
            Mic::open(device.as_deref()).map_err(|e| explain(&e))?
        };
        *lock(&state.voice) = Some(Voice { mic, take: None });
        Ok(())
    })
    .await
}

#[tauri::command]
pub fn voice_status(state: State<'_, AppState>) -> Reply<VoiceStatus> {
    let voice = lock(&state.voice);
    let voice = voice.as_ref().ok_or_else(not_open)?;
    Ok(VoiceStatus {
        level: voice.mic.level(),
        lost: voice.mic.is_lost(),
    })
}

/// เริ่มเก็บเสียง หน้าจอสั่งเล่น Timeline หลังจากนี้ เวลาที่ตรงกันคำนวณตอนหยุด
#[tauri::command]
pub async fn voice_start(app: AppHandle) -> Reply<()> {
    background(move || {
        let state = app.state::<AppState>();
        let session = state.with_session(|s| Ok(s.id))?;
        let raw = raw_folder(&app)?.join(format!("{}.f32", Uuid::new_v4()));
        let silent = lock(&state.preferences).voice.mute_project;
        let mut voice = lock(&state.voice);
        let voice = voice.as_mut().ok_or_else(not_open)?;
        voice.mic.start(&raw).map_err(|e| file_problem(&e))?;
        voice.take = Some(Take {
            raw,
            session,
            pressed: Instant::now(),
        });
        state.player.set_silent(silent);
        Ok(())
    })
    .await
}

/// ทิ้งเสียงที่กำลังอัด
fn discard(voice: &mut Voice) {
    if let Some(take) = voice.take.take() {
        let _ = voice.mic.stop();
        let _ = std::fs::remove_file(take.raw);
    }
}

fn close(state: &AppState) {
    if let Some(mut voice) = lock(&state.voice).take() {
        discard(&mut voice);
    }
    state.player.set_silent(false);
}

#[tauri::command]
pub async fn voice_cancel(app: AppHandle) -> Reply<()> {
    background(move || {
        let state = app.state::<AppState>();
        if let Some(voice) = lock(&state.voice).as_mut() {
            discard(voice);
        }
        state.player.set_silent(false);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn voice_close(app: AppHandle) -> Reply<()> {
    background(move || {
        close(&app.state::<AppState>());
        Ok(())
    })
    .await
}

/// จบการอัดแล้ววางที่ `at` เป็น Undo ขั้นเดียว
///
/// `token` คือการเล่นที่เริ่มพร้อมการอัด ไม่ระบุเมื่ออัดโดยไม่มีอะไรให้เล่น
/// `track` ไม่ระบุคือสร้าง track ใหม่พร้อม Filter ที่ตั้งไว้
#[tauri::command]
pub async fn voice_stop(
    app: AppHandle,
    at: Frame,
    token: Option<u32>,
    track: Option<TrackId>,
) -> Reply<VoiceTake> {
    background(move || {
        let state = app.state::<AppState>();
        let settings = lock(&state.preferences).voice.clone();
        let (take, recording) = {
            let mut voice = lock(&state.voice);
            let voice = voice.as_mut().ok_or_else(not_open)?;
            let take = voice.take.take().ok_or_else(not_open)?;
            (take, voice.mic.stop())
        };
        state.player.set_silent(false);
        // เสียงดิบไม่ใช้อีก ไม่ว่าจะวางสำเร็จหรือไม่
        let result = recording
            .map_err(|e| file_problem(&e))
            .and_then(|recording| {
                let recording = recording.ok_or_else(|| {
                    UserError::logged(
                        "VOICE_SILENT",
                        "ไม่มีเสียงเข้ามาจากไมค์",
                        "ตรวจว่าไมค์เปิดอยู่ และ Windows อนุญาตให้แอปเดสก์ท็อปใช้ไมค์",
                        "no samples were captured",
                    )
                })?;
                let began = token.and_then(|t| state.player.started(t));
                let delay = Duration::from_millis(settings.delay_ms.into());
                let skip = recording.seconds_at(began.unwrap_or(take.pressed), delay);
                place(
                    &app,
                    &recording,
                    take.session,
                    Placing {
                        at,
                        skip,
                        track,
                        filters: settings.filters,
                    },
                )
            });
        let _ = std::fs::remove_file(&take.raw);
        result
    })
    .await
}

struct Placing {
    at: Frame,
    /// วินาทีในไฟล์ที่ตรงกับ `at`
    skip: f64,
    track: Option<TrackId>,
    filters: Vec<Filter>,
}

fn place(
    app: &AppHandle,
    recording: &microphone::Recording,
    session: Uuid,
    placing: Placing,
) -> Reply<VoiceTake> {
    let state = app.state::<AppState>();
    let tools = app.state::<Tools>();
    let tools = tools.get()?;
    let (current, path) = state.with_session(|s| Ok((s.id, s.path.clone())))?;
    let replaced = || {
        UserError::logged(
            "PROJECT_CHANGED",
            "ทำไม่สำเร็จ เพราะเปลี่ยนโปรเจกต์ระหว่างทำงาน",
            "ลองอีกครั้งในโปรเจกต์ที่ต้องการ",
            "session replaced during recording",
        )
    };
    if current != session {
        return Err(replaced());
    }
    let id = Uuid::new_v4();
    let name = format!(
        "{}{}.wav",
        AssetKind::Voice.prefix(),
        &id.simple().to_string()[..8]
    );
    let wav = assets_folder(app, path.as_deref(), AssetKind::Voice)?.join(name);
    recording.save(&wav).map_err(|e| file_problem(&e))?;
    let applied = (|| {
        let media = MediaRef {
            id,
            ..import::inspect(tools, &wav)?
        };
        let source_in = Ticks((placing.skip * Ticks::PER_SECOND as f64).round() as i64);
        state.with_session(|s| {
            if s.id != session {
                return Err(replaced());
            }
            // track ที่เลือกอาจถูกลบหรือเลิกทำไปแล้ว เสียงที่อัดต้องไม่หายเพราะเรื่องนี้
            let track = placing
                .track
                .filter(|id| s.history.current().find_track(*id).is_some());
            s.history.apply(Command::Batch(vec![
                Command::AddMedia(vec![media]),
                Command::Timeline(TimelineCommand::AddVoice {
                    media: id,
                    track,
                    filters: placing.filters,
                    at: placing.at,
                    source_in,
                }),
            ]))?;
            Ok(s.view())
        })
    })();
    match applied {
        Ok(view) => {
            let seconds = recording.seconds() - placing.skip;
            tracing::info!(seconds, dropped = recording.dropped, "recorded voice");
            Ok(VoiceTake {
                view,
                seconds,
                dropped: recording.dropped as f64 / f64::from(recording.sample_rate),
            })
        }
        // เสียงที่พูดไปแล้วทำซ้ำไม่ได้ จึงเก็บไฟล์ไว้ให้นำเข้าเอง
        Err(e) => Err(UserError {
            hint: format!("เสียงที่อัดยังอยู่ที่ {} นำเข้าไฟล์นี้เองได้", wav.display()),
            ..e
        }),
    }
}
