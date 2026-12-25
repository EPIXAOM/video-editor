//! นำเข้าและส่งออกคำบรรยายเป็นไฟล์ SRT หรือ WebVTT

use crate::diagnostics::background;
use crate::dialogs;
use crate::error::UserError;
use crate::state::{AppState, SessionView};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State, WebviewWindow};
use ts_rs::TS;
use ve_core::subtitle::{self, MAX_CUES};
use ve_core::text::Text;
use ve_core::timeline::TrackId;
use ve_core::{Command, EditError, TimelineCommand};

type Reply<T> = Result<T, UserError>;

/// ไฟล์คำบรรยายของหนังทั้งเรื่องไม่ถึง 1 MB
const MAX_BYTES: u64 = 20_000_000;

/// รูปแบบเริ่มต้นของคำบรรยายสำหรับขนาดภาพของโปรเจกต์
#[derive(Serialize, TS)]
#[ts(export)]
pub struct SubtitleStyle {
    text: Text,
    x: f64,
    y: f64,
}

#[tauri::command]
pub fn subtitle_style(state: State<'_, AppState>) -> Reply<SubtitleStyle> {
    let project = state.with_session(|s| Ok(s.history.current()))?;
    let settings = &project.settings;
    let (text, x, y) = subtitle::default_style(settings.width, settings.height);
    Ok(SubtitleStyle { text, x, y })
}

#[derive(Serialize, TS)]
#[ts(export)]
pub struct SubtitleImport {
    view: SessionView,
    count: usize,
}

fn read(path: &Path) -> Reply<Vec<u8>> {
    let failed = |e: std::io::Error| {
        UserError::logged(
            "SUBTITLE_READ",
            "อ่านไฟล์คำบรรยายไม่ได้",
            "ตรวจว่าไฟล์ยังอยู่และไม่ได้เปิดค้างในโปรแกรมอื่น",
            format!("{}: {e}", path.display()),
        )
    };
    if std::fs::metadata(path).map_err(failed)?.len() > MAX_BYTES {
        return Err(UserError::logged(
            "SUBTITLE_SIZE",
            "ไฟล์ใหญ่เกินไปสำหรับคำบรรยาย",
            "เลือกไฟล์ .srt หรือ .vtt ซึ่งปกติมีขนาดไม่ถึง 1 MB",
            path.display(),
        ));
    }
    std::fs::read(path).map_err(failed)
}

/// วางทุกบรรทัดใน track คำบรรยายใหม่ None เมื่อผู้ใช้กดยกเลิก
#[tauri::command]
pub async fn import_subtitles(
    app: AppHandle,
    window: WebviewWindow,
) -> Reply<Option<SubtitleImport>> {
    background(move || {
        let Some(path) = dialogs::pick_subtitles(&window) else {
            return Ok(None);
        };
        let texts = subtitle::parse(&subtitle::decode(&read(&path)?));
        if texts.is_empty() {
            return Err(UserError::logged(
                "SUBTITLE_EMPTY",
                "ไม่พบคำบรรยายในไฟล์นี้",
                "ใช้ไฟล์ .srt หรือ .vtt ที่มีเวลาแบบ 00:00:01,000 --> 00:00:03,000",
                path.display(),
            ));
        }
        if texts.len() > MAX_CUES {
            return Err(EditError::TooManyCues.into());
        }
        let state = app.state::<AppState>();
        state.with_session(|s| {
            let settings = &s.history.current().settings;
            let cues = subtitle::to_cues(&texts, settings.frame_rate);
            let (text, x, y) = subtitle::default_style(settings.width, settings.height);
            s.history
                .apply(Command::Timeline(TimelineCommand::AddSubtitles {
                    track: None,
                    text: Box::new(text),
                    x,
                    y,
                    cues,
                }))?;
            Ok(Some(SubtitleImport {
                view: s.view(),
                count: texts.len(),
            }))
        })
    })
    .await
}

/// คืนตำแหน่งไฟล์ที่บันทึก None เมื่อผู้ใช้กดยกเลิก
#[tauri::command]
pub async fn export_subtitles(
    app: AppHandle,
    window: WebviewWindow,
    track: TrackId,
) -> Reply<Option<PathBuf>> {
    background(move || {
        let state = app.state::<AppState>();
        let (project, name) =
            state.with_session(|s| Ok((s.history.current(), s.view().name().to_owned())))?;
        let track = project
            .find_track(track)
            .ok_or(EditError::UnknownTrack(track))?;
        let text = subtitle::to_srt(&subtitle::cues_of(track), project.settings.frame_rate);
        if text.is_empty() {
            return Err(UserError::logged(
                "SUBTITLE_NONE",
                "track นี้ยังไม่มีคำบรรยาย",
                "เพิ่มคำบรรยายอย่างน้อยหนึ่งบรรทัดก่อน",
                "no cues",
            ));
        }
        let Some(mut path) = dialogs::pick_subtitle_path(&window, &name) else {
            return Ok(None);
        };
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("srt"))
        {
            let mut with_extension = path.into_os_string();
            with_extension.push(".srt");
            path = PathBuf::from(with_extension);
        }
        ve_storage::atomic::write(&path, text.as_bytes())?;
        Ok(Some(path))
    })
    .await
}
