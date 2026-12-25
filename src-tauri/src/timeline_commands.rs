use crate::error::UserError;
use crate::state::{AppState, SessionView};
use serde::Serialize;
use std::sync::Arc;
use std::time::Duration;
use tauri::State;
use tauri::ipc::{Channel, InvokeResponseBody};
use ts_rs::TS;
use ve_core::timeline::{Frame, TrackId};
use ve_core::{Command, EditError, TimelineCommand};
use ve_playback::{Event, PlaybackError};

type Reply<T> = Result<T, UserError>;

const MAX_AUDIO_DELAY_MS: u32 = 500;

/// ข้อความ JSON ใน channel เดียวกับภาพ ภาพส่งเป็นข้อมูลดิบ
#[derive(Serialize, TS)]
#[ts(export)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum PlayerMessage {
    State {
        playing: bool,
        #[ts(type = "number")]
        frame: Frame,
        token: u32,
    },
    /// ยอดคลื่นซ้ายขวาในช่วงที่เพิ่งดังไป 1.0 คือเต็มที่
    Levels {
        /// ตามลำดับ track เสียงใน `ids`
        tracks: Vec<[f32; 2]>,
        #[ts(type = "string[]")]
        ids: Vec<TrackId>,
        master: [f32; 2],
    },
    Problem {
        error: UserError,
    },
}

/// เทียบก่อนและหลังปรับสีบนจอภาพ `split` คือสัดส่วนจากซ้ายที่แสดงภาพก่อนปรับ
#[tauri::command]
pub fn set_compare(state: State<'_, AppState>, split: f64) {
    state.player.set_compare(split);
}

#[tauri::command]
pub async fn edit_timeline(
    state: State<'_, AppState>,
    command: TimelineCommand,
    gesture: Option<u32>,
) -> Reply<SessionView> {
    state.with_session(|s| {
        // คำสั่งที่ต่อจากคำสั่งก่อนหน้าของการลากเดียวกัน และไม่มีอะไรแก้คั่นกลาง
        let continues = matches!((&s.gesture, gesture), (Some((id, after)), Some(g)) if *id == g && Arc::ptr_eq(after, &s.history.current()));
        let command = Command::Timeline(command);
        let result = if continues {
            s.history.amend(command)
        } else {
            s.history.apply(command)
        };
        match result {
            Ok(()) => {
                s.gesture = gesture.map(|g| (g, s.history.current()));
                Ok(s.view())
            }
            // เช่น ลากแล้วปล่อยที่เดิม ไม่ใช่ความผิดพลาดที่ต้องแจ้ง
            // ถ้ายังไม่ได้เพิ่มขั้นของการลากนี้ คำสั่งถัดไปต้องเพิ่มขั้นใหม่ ไม่ใช่แก้ขั้นก่อนหน้า
            Err(EditError::NoChange) => {
                if !continues {
                    s.gesture = None;
                }
                Ok(s.view())
            }
            Err(e) => Err(e.into()),
        }
    })
}

#[tauri::command]
pub fn player_attach(state: State<'_, AppState>, channel: Channel<InvokeResponseBody>) {
    state.player.attach(Box::new(move |event| {
        let message = match event {
            Event::Picture(bytes) => InvokeResponseBody::Raw(bytes),
            Event::State {
                playing,
                frame,
                token,
                stats,
            } => {
                if !playing && stats.shown > 0 {
                    tracing::debug!(?stats, "playback stopped");
                }
                json(&PlayerMessage::State {
                    playing,
                    frame,
                    token,
                })
            }
            Event::Levels { tracks, master } => {
                let (ids, tracks) = tracks.into_iter().unzip();
                json(&PlayerMessage::Levels {
                    tracks,
                    ids,
                    master,
                })
            }
            Event::Problem(e) => json(&PlayerMessage::Problem { error: explain(&e) }),
        };
        // ส่งไม่ได้เมื่อหน้าจอกำลังปิดหรือโหลดใหม่
        let _ = channel.send(message);
    }));
}

fn json(message: &PlayerMessage) -> InvokeResponseBody {
    InvokeResponseBody::Json(serde_json::to_string(message).unwrap_or_else(|_| "null".into()))
}

fn explain(e: &PlaybackError) -> UserError {
    match e {
        PlaybackError::Media(e) => UserError::media(e),
        PlaybackError::Device(detail) => UserError::logged(
            "AUDIO_DEVICE",
            "ใช้ลำโพงหรือหูฟังไม่ได้ จึงเล่นโดยไม่มีเสียง",
            "ตรวจอุปกรณ์เสียงใน Windows แล้วกดเล่นอีกครั้ง",
            detail,
        ),
        // ตัวเล่นไม่เปิดไมค์
        PlaybackError::NoMicrophone
        | PlaybackError::Microphone(_)
        | PlaybackError::MicrophoneDenied(_) => UserError::internal(e),
    }
}

#[tauri::command]
pub fn player_play(
    state: State<'_, AppState>,
    from: Frame,
    token: u32,
    audio_delay_ms: u32,
    speed: Option<u32>,
) {
    let delay = Duration::from_millis(audio_delay_ms.min(MAX_AUDIO_DELAY_MS).into());
    state.player.set_audio_delay(delay);
    state.player.set_speed(speed.unwrap_or(100));
    state.player.play(from, token);
}

#[tauri::command]
pub fn player_pause(state: State<'_, AppState>) {
    state.player.pause();
}

#[tauri::command]
pub fn player_seek(state: State<'_, AppState>, frame: Frame, token: u32) {
    state.player.seek(frame, token);
}
