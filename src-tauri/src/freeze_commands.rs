//! Freeze Frame: ภาพของ Playhead เป็นภาพนิ่ง แทรกลง Timeline, เพิ่มเข้า Media หรือบันทึกเป็นไฟล์

use crate::Tools;
use crate::diagnostics::background;
use crate::dialogs;
use crate::error::UserError;
use crate::state::{AppState, SessionView, lock};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Manager, WebviewWindow};
use uuid::Uuid;
use ve_core::edit::PasteItem;
use ve_core::media::MediaRef;
use ve_core::timeline::{Frame, NORMAL_SPEED};
use ve_core::{Command, Project, Ticks, TimelineCommand};
use ve_media::{import, still};
use ve_storage::assets::{self, AssetKind};

type Reply<T> = Result<T, UserError>;

/// ท้าย Timeline ใช้เฟรมสุดท้าย เหมือนที่ Monitor แสดง
fn shown_frame(project: &Project, frame: Frame) -> Reply<Frame> {
    let frame = frame.min(project.end() - 1).max(0);
    if project.visual_at(frame).0.is_none() {
        return Err(UserError::logged(
            "NO_PICTURE",
            "ที่ Playhead ไม่มีภาพ",
            "เลื่อน Playhead ไปที่คลิปภาพที่ไม่ได้ซ่อนไว้",
            format!("no visual clip at {frame}"),
        ));
    }
    Ok(frame)
}

/// ที่เก็บไฟล์ที่โปรแกรมสร้างให้โปรเจกต์ ไว้ข้างไฟล์โปรเจกต์ใน `<ชื่อ>.assets/<kind>`
/// ถ้ายังไม่ได้บันทึกโปรเจกต์ ไว้ในโฟลเดอร์ข้อมูลของโปรแกรม
pub fn assets_folder(
    app: &AppHandle,
    project_path: Option<&Path>,
    kind: AssetKind,
) -> Reply<PathBuf> {
    let folder = match project_path {
        Some(path) => assets::beside(path).join(kind.folder()),
        None => crate::data_dir(app)
            .map_err(UserError::internal)?
            .join(kind.folder()),
    };
    std::fs::create_dir_all(&folder).map_err(|e| {
        UserError::logged(
            "ASSETS_FOLDER",
            "สร้างโฟลเดอร์เก็บไฟล์ของโปรเจกต์ไม่ได้",
            "ตรวจว่ามีสิทธิ์เขียนในโฟลเดอร์ของโปรเจกต์ และดิสก์ยังมีที่ว่าง",
            format!("{}: {e}", folder.display()),
        )
    })?;
    Ok(folder)
}

/// `insert` จริงคือแทรกที่ Playhead ใน track ของภาพนั้นและดันส่วนหลังออกทุก track
/// ถ้าไม่ใช่ เพิ่มเข้า Media อย่างเดียว ทั้งสองแบบเป็น Undo ขั้นเดียว
#[tauri::command]
pub async fn freeze_frame(app: AppHandle, frame: Frame, insert: bool) -> Reply<SessionView> {
    background(move || {
        let state = app.state::<AppState>();
        let tools = app.state::<Tools>();
        let tools = tools.get()?;
        let (session_id, project, path) =
            state.with_session(|s| Ok((s.id, s.history.current(), s.path.clone())))?;
        let shown = shown_frame(&project, frame)?;
        // track ของภาพที่เห็น ถ้ามีหลาย track ภาพ ภาพนิ่งจึงอยู่ชั้นเดียวกับต้นทาง
        let top = project.visual_at(shown).0.map(|c| c.id);
        let track = project
            .tracks
            .iter()
            .find(|t| t.clips.iter().any(|c| Some(c.id) == top))
            .map(|t| t.id);
        let folder = assets_folder(&app, path.as_deref(), AssetKind::Freeze)?;
        let id = Uuid::new_v4();
        let name = format!(
            "{}{} {}.png",
            AssetKind::Freeze.prefix(),
            timecode(&project, shown),
            &id.simple().to_string()[..6]
        );
        let png = folder.join(name);
        still::save_png(tools, Arc::clone(&project), shown, &png)?;
        let media = MediaRef {
            id,
            ..import::inspect(tools, &png)?
        };
        let mut commands = vec![Command::AddMedia(vec![media])];
        if let (true, Some(track)) = (insert, track) {
            // ความยาวตามที่ตั้งไว้ ไม่ใช่ความยาวของภาพนิ่งทั่วไป เพราะ Freeze Frame มักใช้ค้างภาพเพียงครู่เดียว
            let seconds = lock(&state.preferences).freeze_seconds;
            let rate = project.settings.frame_rate;
            let duration = rate
                .frames(Ticks(i64::from(seconds) * Ticks::PER_SECOND))
                .max(1);
            commands.push(Command::Timeline(TimelineCommand::Paste {
                items: vec![PasteItem {
                    track,
                    media: id,
                    sound: 0,
                    text: None,
                    offset: 0,
                    duration,
                    source_in: Ticks(0),
                    speed: NORMAL_SPEED,
                    link: None,
                    // ภาพนิ่งคือภาพรวมทุก track ที่เห็นอยู่แล้ว จึงไม่ย่อหรือหมุนซ้ำ
                    transform: Default::default(),
                    effects: Vec::new(),
                    transitions: Default::default(),
                    volume: ve_core::timeline::full_volume(),
                }],
                at: frame.min(project.end()),
                insert: true,
            }));
        }
        let applied = state.with_session(|s| {
            if s.id != session_id {
                return Err(UserError::logged(
                    "PROJECT_CHANGED",
                    "ทำไม่สำเร็จ เพราะเปลี่ยนโปรเจกต์ระหว่างทำงาน",
                    "ลองอีกครั้งในโปรเจกต์ที่ต้องการ",
                    "session replaced during freeze frame",
                ));
            }
            s.history.apply(Command::Batch(commands))?;
            Ok(s.view())
        });
        if applied.is_err() {
            // ไม่ได้ใช้ภาพนี้ จึงไม่ทิ้งไฟล์ไว้
            let _ = std::fs::remove_file(&png);
        }
        tracing::info!(shown, insert, "freeze frame");
        applied
    })
    .await
}

/// คืนตำแหน่งไฟล์ที่บันทึก หรือ None เมื่อผู้ใช้ยกเลิก
#[tauri::command]
pub async fn export_frame(
    app: AppHandle,
    window: WebviewWindow,
    frame: Frame,
) -> Reply<Option<PathBuf>> {
    background(move || {
        let state = app.state::<AppState>();
        let tools = app.state::<Tools>();
        let tools = tools.get()?;
        let (project, name) =
            state.with_session(|s| Ok((s.history.current(), s.view().name().to_owned())))?;
        let shown = shown_frame(&project, frame)?;
        let suggested = format!("{name} {}", timecode(&project, shown));
        let Some(mut path) = dialogs::pick_image_path(&window, &suggested) else {
            return Ok(None);
        };
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("png"))
        {
            let mut with_extension = path.into_os_string();
            with_extension.push(".png");
            path = PathBuf::from(with_extension);
        }
        still::save_png(tools, project, shown, &path)?;
        tracing::info!(shown, "exported frame");
        Ok(Some(path))
    })
    .await
}

/// ชั่วโมง-นาที-วินาที-เฟรม ใช้ขีดแทนโคลอนเพราะ Windows ไม่ให้ใช้ในชื่อไฟล์
fn timecode(project: &Project, frame: Frame) -> String {
    let rate = project.settings.frame_rate;
    let per_second = (i64::from(rate.num) + i64::from(rate.den) - 1) / i64::from(rate.den);
    let seconds = frame / per_second.max(1);
    format!(
        "{:02}-{:02}-{:02}-{:02}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
        frame % per_second.max(1)
    )
}
