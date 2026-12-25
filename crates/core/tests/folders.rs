//! โฟลเดอร์ของไฟล์ในโปรเจกต์
#![allow(clippy::unwrap_used)]

use uuid::Uuid;
use ve_core::folder::Folder;
use ve_core::media::{FrameRate, MediaInfo, MediaKind, MediaRef, VideoInfo};
use ve_core::{Command, EditError, History, Project, Settings, TimelineCommand as T};

fn media(name: &str) -> MediaRef {
    MediaRef {
        id: Uuid::new_v4(),
        path: format!("C:/{name}").into(),
        size_bytes: 1,
        fingerprint: name.into(),
        info: MediaInfo {
            container: "png".into(),
            kind: MediaKind::Image,
            duration: None,
            video: Some(VideoInfo {
                codec: "png".into(),
                width: 100,
                height: 100,
                frame_rate: None,
                pixel_format: "rgb24".into(),
            }),
            audio: None,
            more_audio: None,
        },
    }
}

/// a, b, c อยู่ชั้นนอกสุด
fn history() -> (History, Vec<Uuid>) {
    let settings = Settings {
        width: 1920,
        height: 1080,
        frame_rate: FrameRate { num: 30, den: 1 },
        sample_rate: 48_000,
    };
    let mut h = History::opened(Project::new("t".into(), settings).unwrap());
    let items: Vec<_> = ["a", "b", "c"].map(media).into();
    let ids = items.iter().map(|m| m.id).collect();
    h.apply(Command::AddMedia(items)).unwrap();
    (h, ids)
}

fn run(h: &mut History, command: T) -> Result<(), EditError> {
    h.apply(Command::Timeline(command))
}

fn add(h: &mut History, parent: Option<Uuid>, name: &str) -> Uuid {
    let name = name.into();
    run(h, T::AddFolder { parent, name }).unwrap();
    h.current().folders.last().unwrap().id
}

fn to(media: &[Uuid], folders: &[Uuid], to: Option<Uuid>) -> T {
    T::MoveToFolder {
        media: media.to_vec(),
        folders: folders.to_vec(),
        to,
    }
}

fn find(h: &History, id: Uuid) -> Folder {
    let project = h.current();
    project.folders.iter().find(|f| f.id == id).unwrap().clone()
}

fn names(items: &[&str]) -> Vec<String> {
    items.iter().map(|&n| n.into()).collect()
}

#[test]
fn folders_are_made_named_and_nested() {
    let (mut h, _) = history();
    let a = add(&mut h, None, "  ทริป ");
    assert_eq!(find(&h, a).name, "ทริป");
    let twin = add(&mut h, None, "ทริป");
    assert_eq!(find(&h, twin).name, "ทริป (2)");
    // คนละชั้นใช้ชื่อเดียวกันได้
    let inner = add(&mut h, Some(a), "ทริป");
    assert_eq!(find(&h, inner).name, "ทริป");
    assert_eq!(find(&h, inner).parent, Some(a));
    let rename = |name: &str| T::RenameFolder {
        folder: a,
        name: name.into(),
    };
    run(&mut h, rename("ทะเล")).unwrap();
    assert_eq!(find(&h, a).name, "ทะเล");
    assert_eq!(run(&mut h, rename("  ")), Err(EditError::BadFolderName));
}

#[test]
fn files_and_folders_move_but_never_into_themselves() {
    let (mut h, ids) = history();
    let a = add(&mut h, None, "a");
    let b = add(&mut h, Some(a), "b");
    run(&mut h, to(&ids[..2], &[], Some(a))).unwrap();
    assert_eq!(find(&h, a).media, ids[..2]);
    run(&mut h, to(&ids[1..], &[], Some(b))).unwrap();
    assert_eq!(find(&h, a).media, ids[..1]);
    assert_eq!(find(&h, b).media, ids[1..]);
    // ย้ายไปที่เดิมไม่เปลี่ยนอะไร แม้ลำดับ
    assert_eq!(
        run(&mut h, to(&ids[1..2], &[], Some(b))),
        Err(EditError::NoChange)
    );
    let inside = run(&mut h, to(&[], &[a], Some(b)));
    assert_eq!(inside, Err(EditError::FolderInItself));
    let itself = run(&mut h, to(&[], &[a], Some(a)));
    assert_eq!(itself, Err(EditError::FolderInItself));
    run(&mut h, to(&ids, &[b], None)).unwrap();
    assert_eq!(find(&h, b).parent, None);
    assert!(h.current().folders.iter().all(|f| f.media.is_empty()));
}

#[test]
fn removing_takes_the_contents_and_dissolving_keeps_them() {
    let (mut h, ids) = history();
    let a = add(&mut h, None, "a");
    let b = add(&mut h, Some(a), "b");
    let c = add(&mut h, Some(b), "c");
    run(&mut h, to(&ids[..1], &[], Some(b))).unwrap();
    run(&mut h, to(&ids[1..2], &[], Some(c))).unwrap();

    run(&mut h, T::DissolveFolder { folder: b }).unwrap();
    assert_eq!(find(&h, a).media, ids[..1]);
    assert_eq!(find(&h, c).parent, Some(a));

    let place = T::Place {
        media: vec![ids[1]],
        at: None,
        track: None,
        mode: None,
    };
    run(&mut h, place).unwrap();
    let remove = || Command::RemoveItems {
        media: vec![ids[2]],
        folders: vec![a],
    };
    assert_eq!(h.apply(remove()), Err(EditError::MediaInUse(ids[1])));
    h.undo();
    h.apply(remove()).unwrap();
    assert!(h.current().folders.is_empty() && h.current().media.is_empty());
    h.undo();
    assert_eq!(h.current().folders.len(), 2);

    // นำไฟล์ออกอย่างเดียว โฟลเดอร์ต้องไม่เหลือไฟล์ที่ไม่มีจริง
    h.apply(Command::RemoveMedia(vec![ids[0]])).unwrap();
    assert!(find(&h, a).media.is_empty());
    assert_eq!(h.current().check_timeline(), Ok(()));
}

#[test]
fn imported_files_follow_the_folders_on_disk() {
    let (mut h, ids) = history();
    let mine = add(&mut h, None, "ของฉัน");
    run(&mut h, to(&ids[2..], &[], Some(mine))).unwrap();
    let day = names(&["ทริป", "วัน 1"]);
    let items = vec![
        (names(&["ทริป"]), ids[0]),
        (day.clone(), ids[1]),
        (day.clone(), ids[2]),
        (day, Uuid::new_v4()),
    ];
    let file = |into| Command::FileMedia {
        into,
        items: items.clone(),
    };
    h.apply(file(None)).unwrap();
    let project = h.current();
    assert_eq!(project.folders.len(), 3);
    let trip = project.folders.iter().find(|f| f.name == "ทริป").unwrap();
    let day = project.folders.iter().find(|f| f.name == "วัน 1").unwrap();
    assert_eq!((trip.parent, day.parent), (None, Some(trip.id)));
    assert_eq!((&trip.media[..], &day.media[..]), (&ids[..1], &ids[1..2]));
    // ไฟล์ที่จัดไว้เองแล้วอยู่ที่เดิม
    assert_eq!(find(&h, mine).media, ids[2..]);
    assert_eq!(h.apply(file(None)), Err(EditError::NoChange));

    // เข้าไปในโฟลเดอร์ที่เปิดอยู่ และไม่ล้มถ้าโฟลเดอร์นั้นถูกลบไปแล้ว
    h.undo();
    h.apply(file(Some(mine))).unwrap();
    let project = h.current();
    let trip = project.folders.iter().find(|f| f.name == "ทริป").unwrap();
    assert_eq!(trip.parent, Some(mine));
    h.undo();
    h.apply(file(Some(Uuid::new_v4()))).unwrap();
    assert_eq!(h.current().folders.len(), 3);
}

#[test]
fn broken_folders_are_refused() {
    let (mut h, ids) = history();
    let a = add(&mut h, None, "a");
    let b = add(&mut h, Some(a), "b");
    run(&mut h, to(&ids[..1], &[], Some(a))).unwrap();
    let broken = |change: fn(&mut Project)| {
        let mut project = (*h.current()).clone();
        change(&mut project);
        project.check_timeline().is_err()
    };
    assert!(!broken(|_| ()));
    assert!(broken(|p| p.folders[0].parent = Some(p.folders[1].id)));
    assert!(broken(|p| p.folders[0].parent = Some(p.folders[0].id)));
    assert!(broken(|p| p.folders[1].parent = Some(Uuid::nil())));
    assert!(broken(|p| p.folders[1].id = p.folders[0].id));
    assert!(broken(|p| p.folders[1].media = p.folders[0].media.clone()));
    assert!(broken(|p| p.folders[1].media = vec![Uuid::nil()]));
    assert!(broken(|p| p.folders[1].name.clear()));
    let _ = b;
}

#[test]
fn a_pin_can_be_undone_and_goes_with_its_folder() {
    let (mut h, _) = history();
    let a = add(&mut h, None, "a");
    let pin = |folder, pinned| T::PinFolder { folder, pinned };
    run(&mut h, pin(a, true)).unwrap();
    assert!(find(&h, a).pinned);
    assert_eq!(run(&mut h, pin(a, true)), Err(EditError::NoChange));
    assert!(h.undo() && !find(&h, a).pinned && h.redo());
    run(&mut h, T::DissolveFolder { folder: a }).unwrap();
    assert_eq!(run(&mut h, pin(a, false)), Err(EditError::UnknownFolder(a)));
}
