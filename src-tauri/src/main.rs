#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod asset_commands;
mod audio_commands;
mod diagnostics;
mod dialogs;
mod effect_commands;
mod error;
mod export_commands;
mod freeze_commands;
mod library_commands;
mod logging;
mod media_commands;
mod preferences;
mod project_commands;
mod state;
mod subtitle_commands;
mod text_commands;
mod timeline_commands;
mod voice_commands;

use state::AppState;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Manager, RunEvent};
use ve_library::Library;
use ve_media::FfmpegTools;
use ve_media::cache::Cache;
use ve_media::proxy::Proxies;
use ve_playback::Player;
use ve_storage::backup::BackupStore;
use ve_storage::database::Database;
use ve_storage::recovery::RecoveryStore;

/// `--bench <ไฟล์ผล.json> [--bench-seconds N]` ให้หน้า Diagnostics วัดเองแล้วปิดโปรแกรม
#[derive(Debug, Clone, Default)]
pub struct BenchArgs {
    pub output: Option<PathBuf>,
    pub seconds: Option<u32>,
}

impl BenchArgs {
    fn parse(args: impl Iterator<Item = String>) -> Self {
        let mut args = args.skip(1);
        let mut parsed = Self::default();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--bench" => parsed.output = args.next().map(PathBuf::from),
                "--bench-seconds" => parsed.seconds = args.next().and_then(|s| s.parse().ok()),
                other => tracing::warn!("ignored argument: {other}"),
            }
        }
        parsed
    }
}

/// เก็บผลการค้นหา FFmpeg ไว้ หน้าต่างจึงยังเปิดได้และแจ้งสาเหตุได้แม้ไม่พบไฟล์
pub struct Tools(Result<FfmpegTools, error::UserError>);

impl Tools {
    pub fn get(&self) -> Result<&FfmpegTools, error::UserError> {
        self.0.as_ref().map_err(Clone::clone)
    }
}

/// UI test ใช้โฟลเดอร์แยก เพื่อไม่ยุ่งกับข้อมูลจริงของผู้ใช้
fn test_data_dir() -> Option<PathBuf> {
    cfg!(debug_assertions)
        .then(|| std::env::var_os("VE_DATA_DIR"))
        .flatten()
        .map(PathBuf::from)
}

pub fn data_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    match test_data_dir() {
        Some(dir) => Ok(dir),
        None => app.path().app_local_data_dir(),
    }
}

fn open_state(
    dir: &Path,
    tools: Option<FfmpegTools>,
) -> Result<AppState, Box<dyn std::error::Error>> {
    std::fs::create_dir_all(dir)?;
    let open = || {
        Database::open(&dir.join("app.db")).or_else(|e| {
            // เสียเพียงรายการล่าสุด ผู้ใช้ยังต้องเปิดงานได้
            tracing::error!("cannot open database, using a temporary one: {e}");
            Database::in_memory()
        })
    };
    let database = open()?;
    // Smart Bin เขียนจาก thread ของตัวเอง จึงใช้การเชื่อมต่อแยก
    let library = Library::start(open()?, tools.clone());
    let cache = Arc::new(Cache::new(dir, u64::MAX));
    let proxies = Proxies::start(tools.clone(), cache.clone());
    let recovery = RecoveryStore::new(dir.join("recovery"))?;
    let state = AppState::new(
        database,
        recovery,
        BackupStore::new(dir.join("backups")),
        cache.clone(),
        proxies.clone(),
        Player::new(tools),
        library,
    );
    state.apply_preferences();
    // มีไฟล์ได้หลายหมื่น จึงไม่ให้หน้าต่างรอ
    std::thread::spawn(move || {
        cache.trim(None);
        proxies.refresh();
    });
    Ok(state)
}

fn main() {
    let mut builder = tauri::Builder::default();
    if test_data_dir().is_none() {
        // เปิดซ้ำแล้วจะไปที่หน้าต่างเดิม ไฟล์กู้คืนของงานที่เปิดอยู่จึงไม่ถูกเข้าใจผิดว่าโปรแกรมล่ม
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }));
    }
    let app = builder
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data = data_dir(app.handle())?;
            app.manage(logging::init(&data.join("logs")));
            tracing::info!(version = env!("CARGO_PKG_VERSION"), "started");

            let bench = BenchArgs::parse(std::env::args());
            if bench.output.is_some()
                && let Some(window) = app.get_webview_window("main")
            {
                // หน้าต่างที่ถูกบังจะถูก WebView2 ลดความเร็ว ผลที่วัดได้จะผิด
                window.set_always_on_top(true)?;
                window.set_focus()?;
            }
            let bundled = app.path().resource_dir()?.join("ffmpeg");
            let tools = FfmpegTools::locate(Some(&bundled));
            let state = open_state(&data, tools.as_ref().ok().cloned())?;
            app.manage(Tools(tools.map_err(Into::into)));
            app.manage(bench);
            app.manage(state);
            let handle = app.handle().clone();
            std::thread::spawn(move || handle.state::<AppState>().autosave_forever());
            // เปิดการ์ดจอไว้ก่อน การปรับค่าภาพครั้งแรกจึงไม่ต้องรอ
            std::thread::spawn(|| drop(ve_render::gpu_info()));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            diagnostics::diagnostics_info,
            diagnostics::prepare_test_video,
            diagnostics::run_stream,
            diagnostics::seek_frame,
            diagnostics::check_encoders,
            diagnostics::graphics_adapter,
            diagnostics::finish_bench,
            project_commands::start_info,
            project_commands::session_view,
            project_commands::new_project,
            project_commands::open_project,
            project_commands::open_recent,
            project_commands::save_project,
            project_commands::close_project,
            project_commands::recover_project,
            project_commands::discard_recovery,
            project_commands::change_settings,
            project_commands::project_versions,
            project_commands::restore_version,
            project_commands::undo,
            project_commands::redo,
            media_commands::import_dialog,
            media_commands::import_folder_dialog,
            media_commands::import_paths,
            media_commands::relink_media,
            media_commands::cancel_import,
            media_commands::remove_media,
            media_commands::missing_media,
            media_commands::media_thumbnail,
            media_commands::reveal_media,
            preferences::preferences,
            preferences::set_preferences,
            preferences::cache_size,
            preferences::clear_cache,
            asset_commands::project_assets,
            asset_commands::asset_content,
            asset_commands::recycle_assets,
            preferences::proxy_attach,
            preferences::make_proxies,
            preferences::cancel_proxies,
            preferences::media_waveform,
            library_commands::library_attach,
            library_commands::library_bins,
            library_commands::bin_files,
            library_commands::add_bin,
            library_commands::remove_bin,
            library_commands::rescan_bin,
            library_commands::use_bin_files,
            timeline_commands::edit_timeline,
            timeline_commands::set_compare,
            timeline_commands::player_attach,
            timeline_commands::player_play,
            timeline_commands::player_pause,
            timeline_commands::player_seek,
            export_commands::pick_export_path,
            export_commands::export_plan,
            export_commands::export_presets,
            export_commands::save_export_preset,
            export_commands::rename_export_preset,
            export_commands::delete_export_preset,
            export_commands::write_export_preset,
            export_commands::import_export_preset,
            export_commands::export_video,
            export_commands::cancel_export,
            export_commands::show_export,
            freeze_commands::freeze_frame,
            freeze_commands::export_frame,
            effect_commands::effect_catalog,
            effect_commands::effect_presets,
            effect_commands::save_preset,
            effect_commands::rename_preset,
            effect_commands::duplicate_preset,
            effect_commands::delete_preset,
            effect_commands::export_preset,
            effect_commands::import_preset,
            text_commands::titles,
            text_commands::save_title,
            text_commands::rename_title,
            text_commands::delete_title,
            text_commands::font_families,
            text_commands::missing_fonts,
            text_commands::measure_text,
            audio_commands::audio_catalog,
            audio_commands::audio_presets,
            audio_commands::save_audio_preset,
            audio_commands::rename_audio_preset,
            audio_commands::delete_audio_preset,
            audio_commands::filter_response,
            subtitle_commands::subtitle_style,
            subtitle_commands::import_subtitles,
            subtitle_commands::export_subtitles,
            voice_commands::microphones,
            voice_commands::voice_open,
            voice_commands::voice_status,
            voice_commands::voice_start,
            voice_commands::voice_cancel,
            voice_commands::voice_stop,
            voice_commands::voice_close,
        ])
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|app, event| {
            if let RunEvent::Exit = event {
                app.state::<AppState>().on_exit();
            }
        }),
        Err(e) => {
            tracing::error!("cannot run application: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bench_arguments() {
        let args = ["app", "--bench", "out.json", "--bench-seconds", "5"];
        let parsed = BenchArgs::parse(args.iter().map(ToString::to_string));
        assert_eq!(parsed.output, Some(PathBuf::from("out.json")));
        assert_eq!(parsed.seconds, Some(5));
    }
}
