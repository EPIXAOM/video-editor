//! คำสั่งของ Smart Bin

use crate::diagnostics::background;
use crate::dialogs;
use crate::error::UserError;
use crate::state::{AppState, SessionView};
use serde::Serialize;
use std::collections::HashMap;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State, WebviewWindow};
use ts_rs::TS;
use uuid::Uuid;
use ve_core::edit::PlaceMode;
use ve_core::media::{MediaId, MediaRef};
use ve_core::timeline::Frame;
use ve_core::{Command, EditError, TimelineCommand};
use ve_library::BinView;
use ve_media::MediaError;

type Reply<T> = Result<T, UserError>;

/// แจ้งว่ารายการเปลี่ยน ให้หน้าจออ่านใหม่
#[derive(Clone, Serialize, TS)]
#[ts(export)]
pub struct LibraryChange {
    /// ไฟล์ใหม่ที่เพิ่งปรากฏในโฟลเดอร์ ไม่รวมการอ่านครั้งแรก
    added: u32,
    folder: String,
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct BinUse {
    /// ไฟล์ที่เพิ่งเข้าโปรเจกต์ ไม่นับไฟล์ที่มีอยู่แล้ว
    added: u32,
    view: SessionView,
}

#[tauri::command]
pub fn library_attach(state: State<'_, AppState>, channel: Channel<LibraryChange>) {
    state.library.attach(Box::new(move |change| {
        // ส่งไม่ได้เมื่อหน้าจอกำลังปิดหรือโหลดใหม่
        let _ = channel.send(LibraryChange {
            added: change.added,
            folder: change.folder.to_string_lossy().into_owned(),
        });
    }));
}

#[tauri::command]
pub async fn library_bins(state: State<'_, AppState>) -> Reply<Vec<BinView>> {
    Ok(state.library.bins())
}

#[tauri::command]
pub async fn bin_files(state: State<'_, AppState>, id: Uuid) -> Reply<Vec<MediaRef>> {
    Ok(state.library.files(id))
}

/// คืน None เมื่อผู้ใช้กดยกเลิก ถ้าเลือกหลายโฟลเดอร์คืนอันแรก
#[tauri::command]
pub async fn add_bin(app: AppHandle, window: WebviewWindow) -> Reply<Option<String>> {
    background(move || {
        let state = app.state::<AppState>();
        let folders = dialogs::pick_media_folder(&window);
        let ids: Vec<Uuid> = folders.iter().map(|f| state.library.add(f)).collect();
        Ok(ids.first().map(Uuid::to_string))
    })
    .await
}

/// นำออกจากรายการเท่านั้น ไฟล์ในโฟลเดอร์ไม่ถูกแตะ
#[tauri::command]
pub async fn remove_bin(state: State<'_, AppState>, id: Uuid) -> Reply<()> {
    state.library.remove(id);
    Ok(())
}

#[tauri::command]
pub async fn rescan_bin(state: State<'_, AppState>, id: Uuid) -> Reply<()> {
    state.library.rescan(id);
    Ok(())
}

/// เพิ่มไฟล์จาก Smart Bin เข้าโปรเจกต์ และวางบน Timeline ถ้า `place` เป็นจริง
/// `folders` คือชื่อโฟลเดอร์แต่ละชั้นของไฟล์ลำดับเดียวกัน ไม่ระบุคือไม่จัดลงโฟลเดอร์
/// `at` เป็น None คือต่อท้าย เลิกทำได้ในครั้งเดียว
#[tauri::command]
pub async fn use_bin_files(
    app: AppHandle,
    ids: Vec<Uuid>,
    folders: Option<Vec<Vec<String>>>,
    place: bool,
    at: Option<Frame>,
    track: Option<Uuid>,
    mode: Option<PlaceMode>,
) -> Reply<BinUse> {
    background(move || {
        let state = app.state::<AppState>();
        let mut chosen: Vec<MediaRef> = Vec::new();
        for id in ids {
            let media = state.library.find(id).ok_or(EditError::UnknownMedia(id))?;
            if !media.path.is_file() {
                return Err(MediaError::FileMissing(media.path).into());
            }
            chosen.push(media);
        }
        state.with_session(|s| {
            let project = s.history.current();
            let lower = |m: &MediaRef| m.path.to_string_lossy().to_lowercase();
            let known: HashMap<String, MediaId> =
                project.media.iter().map(|m| (lower(m), m.id)).collect();
            let mut fresh = Vec::new();
            let mut use_ids = Vec::new();
            for mut media in chosen {
                if let Some(id) = known.get(&lower(&media)) {
                    use_ids.push(*id);
                } else {
                    // ไฟล์เดียวกันอาจถูกชี้ไปที่อื่นในโปรเจกต์แล้ว จึงใช้ id ใหม่เสมอ
                    media.id = Uuid::new_v4();
                    use_ids.push(media.id);
                    fresh.push(media);
                }
            }
            let added = u32::try_from(fresh.len()).unwrap_or(u32::MAX);
            let mut commands = vec![Command::AddMedia(fresh)];
            if let Some(folders) = folders {
                let items = folders.into_iter().zip(use_ids.iter().copied());
                commands.push(Command::FileMedia {
                    into: None,
                    items: items.collect(),
                });
            }
            if place {
                let media = use_ids;
                commands.push(Command::Timeline(TimelineCommand::Place {
                    media,
                    at,
                    track,
                    mode,
                }));
            }
            match s.history.apply(Command::Batch(commands)) {
                Ok(()) | Err(EditError::NoChange) => Ok(BinUse {
                    added,
                    view: s.view(),
                }),
                Err(e) => Err(e.into()),
            }
        })
    })
    .await
}
