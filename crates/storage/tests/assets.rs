//! ไฟล์ที่โปรแกรมสร้าง และโปรเจกต์ที่ใช้
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use uuid::Uuid;
use ve_core::media::{AudioInfo, FrameRate, MediaInfo, MediaKind, MediaRef};
use ve_core::{Command, History, Project, Settings, Ticks, TimelineCommand};
use ve_storage::assets::{AssetKind, Use, beside, find};
use ve_storage::project_file;

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("ve ทดสอบ {}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn file(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "x").unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// โปรเจกต์ที่มีทั้งสองไฟล์ในรายการ แต่วางเฉพาะไฟล์แรกบน Timeline
fn project(placed: &Path, listed: &Path) -> Project {
    let sound = |path: &Path| MediaRef {
        id: Uuid::new_v4(),
        path: path.to_owned(),
        size_bytes: 1,
        fingerprint: String::new(),
        info: MediaInfo {
            kind: MediaKind::Audio,
            container: "wav".into(),
            duration: Some(Ticks(Ticks::PER_SECOND)),
            video: None,
            audio: Some(AudioInfo {
                codec: "pcm".into(),
                sample_rate: 48_000,
                channels: 1,
                title: None,
            }),
            more_audio: None,
        },
    };
    let settings = Settings {
        width: 1920,
        height: 1080,
        frame_rate: FrameRate { num: 30, den: 1 },
        sample_rate: 48_000,
    };
    let media = vec![sound(placed), sound(listed)];
    let id = media[0].id;
    let mut history = History::unsaved(Project::new("งาน".into(), settings).unwrap());
    history.apply(Command::AddMedia(media)).unwrap();
    history
        .apply(Command::Timeline(TimelineCommand::AddVoice {
            media: id,
            track: None,
            filters: vec![],
            at: 0,
            source_in: Ticks(0),
        }))
        .unwrap();
    history.current().as_ref().clone()
}

fn used(project: &str, on_timeline: bool) -> Use {
    Use {
        project: project.into(),
        on_timeline,
    }
}

#[test]
fn files_are_listed_with_the_projects_that_use_them() {
    let dir = Folder::new();
    let data = dir.0.join("ข้อมูล");
    let one = dir.file("หนัง.assets/voice/เสียงพากย์ 11111111.wav");
    let two = dir.file("หนัง.assets/voice/เสียงพากย์ 22222222.wav");
    let three = dir.file("หนัง.assets/freeze/ภาพนิ่ง 00-00 abcdef.png");
    let loose = dir.file("ข้อมูล/voice/เสียงพากย์ 33333333.wav");
    // ของผู้ใช้เองไม่อยู่ในรายการ
    dir.file("หนัง.assets/voice/เพลงของฉัน.wav");
    dir.file("หนัง.assets/voice/เสียงพากย์ 1.txt");
    let main = dir.0.join("หนัง.rvproj");
    project_file::save(&main, &project(&one, &two)).unwrap();
    // บันทึกเป็นอีกไฟล์ข้างกัน ใช้ไฟล์เดิม แม้โปรแกรมไม่เคยเปิด
    project_file::save(&dir.0.join("ฉบับสั้น.rvproj"), &project(&two, &one)).unwrap();

    let open = project(&loose, &one);
    let found = find(
        &data,
        std::slice::from_ref(&main),
        &[("ยังไม่บันทึก".into(), &open)],
    );
    assert!(found.unread.is_empty());
    assert_eq!(found.files.len(), 4);
    let of = |path: &Path| found.files.iter().find(|f| f.path == path).unwrap();
    assert_eq!(
        of(&one).used,
        [
            used("ฉบับสั้น", false),
            used("ยังไม่บันทึก", false),
            used("หนัง", true)
        ]
    );
    assert_eq!(of(&two).used, [used("ฉบับสั้น", true), used("หนัง", false)]);
    assert_eq!(of(&three).used, []);
    assert_eq!(of(&three).kind, AssetKind::Freeze);
    assert_eq!(of(&three).owner.as_deref(), Some(main.as_path()));
    assert_eq!(of(&loose).owner, None);
    assert_eq!(of(&loose).used, [used("ยังไม่บันทึก", true)]);
}

#[test]
fn deleted_projects_keep_their_files_in_the_list_and_unreadable_ones_are_reported() {
    let dir = Folder::new();
    let gone = dir.0.join("ลบแล้ว.rvproj");
    let left = dir.file("ลบแล้ว.assets/voice/เสียงพากย์ 11111111.wav");
    let broken = dir.file("เสีย.rvproj");
    let unplugged = dir.0.join("ไม่ได้เสียบ/งาน.rvproj");
    let found = find(&dir.0, &[gone, broken.clone(), unplugged.clone()], &[]);
    assert_eq!(found.files.len(), 1);
    assert_eq!(found.files[0].path, left);
    assert_eq!(found.files[0].used, []);
    let mut unread = found.unread;
    unread.sort();
    let mut expected = vec![broken, unplugged];
    expected.sort();
    assert_eq!(unread, expected);
}

#[test]
fn only_files_made_by_the_program_count() {
    let kind = |p: &str| AssetKind::of(Path::new(p));
    assert_eq!(
        kind(r"C:\ก.assets\voice\เสียงพากย์ 12345678.wav"),
        Some(AssetKind::Voice)
    );
    assert_eq!(kind(r"C:\ก.assets\freeze\เสียงพากย์ 12345678.wav"), None);
    assert_eq!(kind(r"C:\วิดีโอ\เสียงพากย์ 12345678.wav"), None);
    assert_eq!(
        beside(Path::new(r"C:\ก.ข.rvproj")),
        Path::new(r"C:\ก.ข.assets")
    );
}
