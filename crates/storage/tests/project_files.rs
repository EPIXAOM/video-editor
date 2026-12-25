#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime};
use ve_core::{Project, Ticks};
use ve_storage::backup::BackupStore;
use ve_storage::recovery::RecoveryStore;
use ve_storage::{StorageError, project_file};

const V1: &[u8] = include_bytes!("../../../tests/fixtures/projects/v1.rvproj");

fn temp(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn sample(dir: &Path) -> Project {
    let path = dir.join("ตัวอย่าง v1.rvproj");
    std::fs::write(&path, V1).unwrap();
    project_file::load(&path).unwrap()
}

#[test]
fn version_1_files_still_open() {
    let project = sample(&temp("v1"));
    assert_eq!(project.name, "ตัวอย่าง v1");
    assert_eq!(project.settings.frame_rate.den, 1001);
    assert_eq!(project.media[0].info.duration, Some(Ticks(7_056_000_000)));
}

#[test]
fn save_then_load_returns_the_same_project() {
    let dir = temp("roundtrip");
    let project = sample(&dir);
    let path = dir.join("ตัวอย่าง v1.rvproj");
    project_file::save(&path, &project).unwrap();
    assert_eq!(project_file::load(&path).unwrap(), project);
}

#[test]
fn texts_are_kept_and_unknown_values_get_defaults() {
    use ve_core::text::{Text, TextMotion};
    use ve_core::{Command, History, TimelineCommand as T};
    let dir = temp("text");
    let path = dir.join("ตัวอย่าง v1.rvproj");
    let mut history = History::opened(sample(&dir));
    let text = Text {
        content: "ที่ น้ำ\nปั้น กู้".into(),
        font: "ฟอนต์ที่ไม่มี".into(),
        enter: TextMotion::Type,
        ..Text::default()
    };
    let add = T::AddText {
        text: Box::new(text),
        x: 1.5,
        y: 0.0,
        at: 0,
    };
    history.apply(Command::Timeline(add)).unwrap();
    let project = history.current();
    project_file::save(&path, &project).unwrap();
    assert_eq!(project_file::load(&path).unwrap(), *project);
    let saved = std::fs::read_to_string(&path).unwrap();
    // ไฟล์ที่ไม่มีค่าบางอย่าง เช่นจากรุ่นย่อยก่อนหน้า ได้ค่าเริ่มต้น
    let mut value: serde_json::Value = serde_json::from_str(&saved).unwrap();
    let tracks = value["project"]["tracks"].as_array_mut().unwrap();
    let clips = tracks
        .iter_mut()
        .flat_map(|t| t["clips"].as_array_mut().unwrap());
    for clip in clips.filter(|c| c["text"].is_object()) {
        clip["text"].as_object_mut().unwrap().remove("lineSpacing");
    }
    std::fs::write(&path, value.to_string()).unwrap();
    assert_eq!(project_file::load(&path).unwrap(), *project);
    // ค่าที่ผิดต้องถูกปฏิเสธ ไม่ใช่ทำให้โปรแกรมล้มตอนวาด
    std::fs::write(
        &path,
        value.to_string().replace("\"size\":96.0", "\"size\":-1"),
    )
    .unwrap();
    assert!(project_file::load(&path).is_err());
}

#[test]
fn colour_is_kept_and_files_from_before_it_still_open() {
    use ve_core::effect::EffectKind;
    use ve_core::{Command, History, TimelineCommand as T};
    let dir = temp("color");
    let path = dir.join("ตัวอย่าง v1.rvproj");
    let mut history = History::opened(sample(&dir));
    let run = |history: &mut History, command| history.apply(Command::Timeline(command)).unwrap();
    let media = vec![history.current().media[0].id];
    let place = T::Place {
        media,
        at: None,
        track: None,
        mode: None,
    };
    run(&mut history, place);
    let clip = history.current().tracks[0].clips[0].id;
    let add = T::AddEffect {
        clips: vec![clip],
        kind: EffectKind::Blur,
    };
    run(&mut history, add);

    // ไฟล์รุ่น 5 คือ Effect ที่ไม่มีช่อง curves
    let old = history.current();
    project_file::save(&path, &old).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("curves"));
    let version = format!("\"schemaVersion\": {}", project_file::SCHEMA_VERSION);
    assert!(text.contains(&version));
    std::fs::write(&path, text.replace(&version, "\"schemaVersion\": 5")).unwrap();
    assert_eq!(project_file::load(&path).unwrap(), *old);

    let points = vec![[0.0, 0.0], [0.5, 0.7031], [1.0, 1.0]];
    let effect = uuid::Uuid::nil();
    run(
        &mut history,
        T::SetEffectCurve {
            clip,
            effect,
            curve: "master".into(),
            points,
        },
    );
    let graded = history.current();
    project_file::save(&path, &graded).unwrap();
    assert_eq!(project_file::load(&path).unwrap(), *graded);
    // เส้นที่ใช้ไม่ได้ในไฟล์ต้องถูกปฏิเสธ ไม่ใช่ไปถึงการ์ดจอ
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace("0.7031", "7.031")).unwrap();
    assert!(matches!(
        project_file::load(&path),
        Err(StorageError::Corrupted(_))
    ));
}

#[test]
fn media_is_found_after_moving_the_whole_folder() {
    let dir = temp("moved");
    std::fs::write(dir.join("คลิป 🎬.mp4"), b"x").unwrap();
    assert_eq!(sample(&dir).media[0].path, dir.join("คลิป 🎬.mp4"));
}

#[test]
fn bad_files_have_specific_errors() {
    let dir = temp("bad");
    let load = |bytes: &[u8]| {
        let path = dir.join("bad.rvproj");
        std::fs::write(&path, bytes).unwrap();
        project_file::load(&path)
    };
    assert!(matches!(load(&V1[..300]), Err(StorageError::Corrupted(_))));
    assert!(matches!(load(b"{}"), Err(StorageError::Corrupted(_))));
    let newer = load(br#"{"schemaVersion":99}"#);
    assert!(matches!(
        newer,
        Err(StorageError::NewerVersion { found: 99, .. })
    ));
    let missing = project_file::load(&dir.join("none"));
    assert!(matches!(missing, Err(StorageError::NotFound(_))));
}

#[test]
fn recovery_keeps_the_original_path_and_skips_broken_files() {
    let dir = temp("recovery");
    let project = sample(&dir);
    let original = Path::new("C:/งาน.rvproj");
    let store = RecoveryStore::new(dir.join("store")).unwrap();
    let id = uuid::Uuid::new_v4();
    store.save(id, Some(original), &project).unwrap();
    std::fs::write(dir.join("store/broken.json"), b"{").unwrap();

    let found = store.list().unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].project, project);
    assert_eq!(found[0].original.as_deref(), Some(original));

    assert_eq!(store.load(id).unwrap().project, project);
    store.discard(id).unwrap();
    store.discard(id).unwrap();
    assert!(store.list().unwrap().is_empty());
}

const CRASH_ENV: &str = "VE_TEST_CRASH_FILE";

/// ทำงานเมื่อถูกเรียกเป็น process ลูกจาก test ด้านล่างเท่านั้น
#[test]
fn crash_child() {
    let Some(path) = std::env::var_os(CRASH_ENV).map(PathBuf::from) else {
        return;
    };
    let mut project = project_file::load(&path).unwrap();
    // ทำให้ไฟล์ใหญ่พอที่จะถูกปิดระหว่างเขียนได้จริง
    let media = project.media[0].clone();
    project.media.resize(20_000, media);
    loop {
        project_file::save(&path, &project).unwrap();
    }
}

#[test]
fn killing_the_program_while_saving_never_damages_the_file() {
    let dir = temp("crash");
    let path = dir.join("งาน.rvproj");
    let temporary = dir.join("งาน.rvproj.saving");
    let mut interrupted = 0;
    for _ in 0..12 {
        std::fs::write(&path, V1).unwrap();
        let _ = std::fs::remove_file(&temporary);
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "crash_child"])
            .env(CRASH_ENV, &path)
            .spawn()
            .unwrap();
        let started = Instant::now();
        while !temporary.exists() {
            assert!(
                started.elapsed() < Duration::from_secs(20),
                "child never saved"
            );
            std::thread::yield_now();
        }
        child.kill().unwrap();
        child.wait().unwrap();
        interrupted += usize::from(temporary.exists());
        project_file::load(&path).unwrap();
    }
    assert!(interrupted > 0, "no kill landed in the middle of a write");
}

#[test]
fn earlier_versions_are_kept_and_limited() {
    let dir = temp("backups");
    let store = BackupStore::new(dir.join("backups"));
    let file = dir.join("งาน.rvproj");
    store.keep(&file).unwrap();
    assert!(
        store.list(&file).is_empty(),
        "nothing to keep on first save"
    );

    let mut project = sample(&dir);
    let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    for version in 0..25 {
        store.keep(&file).unwrap();
        project.settings.width = 1000 + version * 2;
        project_file::save(&file, &project).unwrap();
        let written = std::fs::File::options().write(true).open(&file).unwrap();
        written
            .set_modified(start + Duration::from_secs(version.into()))
            .unwrap();
    }
    let kept = store.list(&file);
    let widths: Vec<_> = kept.iter().map(|b| b.project.settings.width).collect();
    let expected: Vec<_> = (4..24).rev().map(|v| 1000 + v * 2).collect();
    assert_eq!(widths, expected);
    let first = store.load(&file, kept[0].saved_at_ms).unwrap().project;
    assert_eq!(first.name, "งาน");
    assert_eq!(first.media[0].id, project.media[0].id);
    assert!(store.list(&dir.join("อื่น.rvproj")).is_empty());
    assert!(matches!(
        store.load(&file, 1),
        Err(StorageError::NotFound(_))
    ));
}

#[test]
fn folders_are_kept_and_files_without_them_still_open() {
    use ve_core::{Command, History, TimelineCommand as T};
    let dir = temp("folders");
    let path = dir.join("ตัวอย่าง v1.rvproj");
    let mut history = History::opened(sample(&dir));
    project_file::save(&path, &history.current()).unwrap();
    assert!(!std::fs::read_to_string(&path).unwrap().contains("folders"));
    assert_eq!(project_file::load(&path).unwrap(), *history.current());

    let name = "ทริป".into();
    let add = T::AddFolder { parent: None, name };
    history.apply(Command::Timeline(add)).unwrap();
    let project = history.current();
    let file = T::MoveToFolder {
        media: vec![project.media[0].id],
        folders: Vec::new(),
        to: Some(project.folders[0].id),
    };
    history.apply(Command::Timeline(file)).unwrap();
    let project = history.current();
    project_file::save(&path, &project).unwrap();
    assert!(!std::fs::read_to_string(&path).unwrap().contains("pinned"));
    assert_eq!(project_file::load(&path).unwrap(), *project);

    let folder = project.folders[0].id;
    let pin = T::PinFolder {
        folder,
        pinned: true,
    };
    history.apply(Command::Timeline(pin)).unwrap();
    project_file::save(&path, &history.current()).unwrap();
    assert_eq!(project_file::load(&path).unwrap(), *history.current());
}
