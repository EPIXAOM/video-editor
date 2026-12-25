use std::path::PathBuf;
use tauri::WebviewWindow;
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};
use ve_core::export::Container;
use ve_storage::project_file::EXTENSION;

const PROJECT_FILTER: &str = "โปรเจกต์ video-editor";

/// UI test กดหน้าต่างเลือกไฟล์ของ Windows ไม่ได้ จึงอ่านคำตอบจากไฟล์แทน
/// มีเฉพาะ debug build
#[cfg(debug_assertions)]
fn scripted() -> Option<Vec<PathBuf>> {
    let script = std::env::var_os("VE_TEST_DIALOG")?;
    let text = std::fs::read_to_string(script).unwrap_or_default();
    Some(text.lines().map(PathBuf::from).collect())
}

#[cfg(not(debug_assertions))]
fn scripted() -> Option<Vec<PathBuf>> {
    None
}

fn builder(window: &WebviewWindow) -> FileDialogBuilder<tauri::Wry> {
    window.dialog().file().set_parent(window)
}

fn to_path(file: FilePath) -> Option<PathBuf> {
    file.into_path().ok()
}

pub fn pick_project(window: &WebviewWindow) -> Option<PathBuf> {
    if let Some(paths) = scripted() {
        return paths.into_iter().next();
    }
    builder(window)
        .add_filter(PROJECT_FILTER, &[EXTENSION])
        .blocking_pick_file()
        .and_then(to_path)
}

pub fn pick_save_path(window: &WebviewWindow, name: &str) -> Option<PathBuf> {
    if let Some(paths) = scripted() {
        return paths.into_iter().next();
    }
    builder(window)
        .add_filter(PROJECT_FILTER, &[EXTENSION])
        .set_file_name(format!("{name}.{EXTENSION}"))
        .blocking_save_file()
        .and_then(to_path)
}

pub fn pick_export_path(
    window: &WebviewWindow,
    name: &str,
    container: Container,
) -> Option<PathBuf> {
    if let Some(paths) = scripted() {
        return paths.into_iter().next();
    }
    let extension = container.extension();
    let kind = if container.is_sound() {
        "เสียง"
    } else {
        "วิดีโอ"
    };
    builder(window)
        .add_filter(format!("{kind} {}", extension.to_uppercase()), &[extension])
        .set_file_name(format!("{name}.{extension}"))
        .blocking_save_file()
        .and_then(to_path)
}

pub fn pick_image_path(window: &WebviewWindow, name: &str) -> Option<PathBuf> {
    if let Some(paths) = scripted() {
        return paths.into_iter().next();
    }
    builder(window)
        .add_filter("ภาพ PNG", &["png"])
        .set_file_name(format!("{name}.png"))
        .blocking_save_file()
        .and_then(to_path)
}

/// `kind` คือ (คำอธิบาย, นามสกุล) ของไฟล์ Preset
pub fn pick_preset_path(
    window: &WebviewWindow,
    name: &str,
    (about, extension): (&str, &str),
) -> Option<PathBuf> {
    if let Some(paths) = scripted() {
        return paths.into_iter().next();
    }
    builder(window)
        .add_filter(about, &[extension])
        .set_file_name(format!("{name}.{extension}"))
        .blocking_save_file()
        .and_then(to_path)
}

pub fn pick_preset(window: &WebviewWindow, (about, extension): (&str, &str)) -> Option<PathBuf> {
    if let Some(paths) = scripted() {
        return paths.into_iter().next();
    }
    builder(window)
        .add_filter(about, &[extension])
        .blocking_pick_file()
        .and_then(to_path)
}

pub fn pick_subtitles(window: &WebviewWindow) -> Option<PathBuf> {
    if let Some(paths) = scripted() {
        return paths.into_iter().next();
    }
    builder(window)
        .add_filter("คำบรรยาย SRT และ WebVTT", &["srt", "vtt"])
        .blocking_pick_file()
        .and_then(to_path)
}

pub fn pick_subtitle_path(window: &WebviewWindow, name: &str) -> Option<PathBuf> {
    if let Some(paths) = scripted() {
        return paths.into_iter().next();
    }
    builder(window)
        .add_filter("คำบรรยาย SRT", &["srt"])
        .set_file_name(format!("{name}.srt"))
        .blocking_save_file()
        .and_then(to_path)
}

pub fn pick_media_folder(window: &WebviewWindow) -> Vec<PathBuf> {
    if let Some(paths) = scripted() {
        return paths;
    }
    let folders = builder(window).blocking_pick_folders().unwrap_or_default();
    folders.into_iter().filter_map(to_path).collect()
}

/// เลือกไฟล์ที่จะใช้แทน `name`
pub fn pick_replacement(window: &WebviewWindow, name: &str) -> Option<PathBuf> {
    if let Some(paths) = scripted() {
        return paths.into_iter().next();
    }
    builder(window)
        .set_title(format!("ค้นหา {name}"))
        .add_filter("วิดีโอ เสียง และภาพ", &ve_media::import::EXTENSIONS)
        .blocking_pick_file()
        .and_then(to_path)
}

pub fn pick_media(window: &WebviewWindow) -> Vec<PathBuf> {
    if let Some(paths) = scripted() {
        return paths;
    }
    builder(window)
        .add_filter("วิดีโอ เสียง และภาพ", &ve_media::import::EXTENSIONS)
        .blocking_pick_files()
        .unwrap_or_default()
        .into_iter()
        .filter_map(to_path)
        .collect()
}
