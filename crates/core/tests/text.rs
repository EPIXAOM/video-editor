//! ข้อความบน Timeline: วาง แก้ ตัด และเปลี่ยนค่าโปรเจกต์
#![allow(clippy::unwrap_used)]

use uuid::Uuid;
use ve_core::edit::{Edge, PasteItem};
use ve_core::media::FrameRate;
use ve_core::text::{Color, MAX_CHARS, Text, TextMotion, TextPatch};
use ve_core::timeline::{Clip, TrackKind};
use ve_core::transform::ParamKind;
use ve_core::{Command, EditError, History, Project, Settings, Ticks, TimelineCommand as T};

fn history() -> History {
    let settings = Settings {
        width: 1920,
        height: 1080,
        frame_rate: FrameRate { num: 30, den: 1 },
        sample_rate: 48_000,
    };
    History::opened(Project::new("t".into(), settings).unwrap())
}

fn run(h: &mut History, command: T) -> Result<(), EditError> {
    h.apply(Command::Timeline(command))
}

fn moving() -> Text {
    Text {
        content: "ที่ น้ำ".into(),
        enter: TextMotion::Up,
        exit: TextMotion::Fade,
        ..Text::default()
    }
}

fn add(h: &mut History, at: i64) {
    let text = Box::new(moving());
    run(
        h,
        T::AddText {
            text,
            x: 10.0,
            y: -20.0,
            at,
        },
    )
    .unwrap();
}

/// ข้อความทั้งหมดพร้อมลำดับ track
fn texts(h: &History) -> Vec<(usize, Clip)> {
    let project = h.current();
    let tracks = project.tracks.iter().enumerate();
    tracks
        .flat_map(|(i, t)| t.clips.iter().map(move |c| (i, c.clone())))
        .collect()
}

fn visual_tracks(h: &History) -> usize {
    h.current()
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Visual)
        .count()
}

#[test]
fn a_text_goes_above_everything_shown_at_that_time() {
    let mut h = history();
    let before = visual_tracks(&h);
    add(&mut h, 0);
    let (_, first) = texts(&h)[0].clone();
    assert_eq!((first.start, first.duration), (0, 150));
    assert_eq!(first.transform.param(ParamKind::Y).value, -20.0);
    // ทับช่วงเดิมจึงต้องอยู่ชั้นบน ใช้ track ที่ว่างอยู่แล้วก่อนเพิ่มใหม่
    add(&mut h, 100);
    let found = texts(&h);
    let (low, high) = (&found[0], &found[1]);
    assert!(high.0 > low.0 && high.1.start == 100);
    assert_eq!(visual_tracks(&h), before.max(2));
    // ช่วงที่ว่างใช้ track เดิม และเลิกทำได้ในครั้งเดียวรวมทั้ง track ที่เพิ่ม
    add(&mut h, 300);
    assert_eq!(visual_tracks(&h), before.max(2));
    add(&mut h, 120);
    assert_eq!(visual_tracks(&h), before.max(2) + 1);
    h.undo();
    assert_eq!(visual_tracks(&h), before.max(2));
    let locked: Vec<Uuid> = h.current().tracks.iter().map(|t| t.id).collect();
    for track in locked {
        let lock = T::SetTrack {
            track,
            locked: Some(true),
            hidden: None,
            muted: None,
            solo: None,
            gain_db: None,
        };
        run(&mut h, lock).unwrap();
    }
    add(&mut h, 900);
    assert_eq!(
        visual_tracks(&h),
        before.max(2) + 1,
        "locked tracks are left alone"
    );
}

#[test]
fn only_named_values_change_and_other_clips_are_skipped() {
    let mut h = history();
    add(&mut h, 0);
    add(&mut h, 200);
    let ids: Vec<Uuid> = texts(&h).iter().map(|(_, c)| c.id).collect();
    let patch = Box::new(TextPatch {
        bold: Some(true),
        size: Some(1e6),
        ..TextPatch::default()
    });
    let mut clips = ids.clone();
    clips.push(Uuid::new_v4());
    run(
        &mut h,
        T::SetText {
            clips,
            patch: patch.clone(),
        },
    )
    .unwrap();
    for (_, clip) in texts(&h) {
        let text = clip.text.unwrap();
        assert!(text.bold && text.size == 2000.0);
        assert_eq!(text.content, "ที่ น้ำ");
    }
    let again = run(
        &mut h,
        T::SetText {
            clips: ids,
            patch: patch.clone(),
        },
    );
    assert_eq!(again, Err(EditError::NoChange));
    let nobody = Uuid::new_v4();
    let wrong = run(
        &mut h,
        T::SetText {
            clips: vec![nobody],
            patch,
        },
    );
    assert_eq!(wrong, Err(EditError::NotText(nobody)));
}

#[test]
fn a_title_keeps_the_words() {
    let mut h = history();
    add(&mut h, 0);
    let clips = vec![texts(&h)[0].1.id];
    let title = Text {
        content: "ตัวอย่าง".into(),
        color: Color([1, 2, 3]),
        bold: true,
        ..Text::default()
    };
    run(
        &mut h,
        T::ApplyTitle {
            clips,
            text: Box::new(title),
            x: 5.0,
            y: 6.0,
        },
    )
    .unwrap();
    let (_, clip) = texts(&h).remove(0);
    let text = clip.text.unwrap();
    assert_eq!(
        (&*text.content, text.color, text.enter),
        ("ที่ น้ำ", Color([1, 2, 3]), TextMotion::None)
    );
    assert_eq!(clip.transform.param(ParamKind::X).value, 5.0);
}

#[test]
fn cutting_a_text_does_not_animate_at_the_cut() {
    let mut h = history();
    add(&mut h, 0);
    run(
        &mut h,
        T::Split {
            at: 60,
            clips: vec![],
        },
    )
    .unwrap();
    let parts = texts(&h);
    let motion = |c: &Clip| c.text.as_ref().map(|t| (t.enter, t.exit)).unwrap();
    assert_eq!(motion(&parts[0].1), (TextMotion::Up, TextMotion::None));
    assert_eq!(motion(&parts[1].1), (TextMotion::None, TextMotion::Fade));
    assert_eq!((parts[1].1.start, parts[1].1.source_in), (60, Ticks(0)));
    // ยืดได้ไม่จำกัดเหมือนภาพนิ่ง และตั้งความเร็วไม่ได้
    let id = parts[1].1.id;
    run(
        &mut h,
        T::Trim {
            clip: id,
            edge: Edge::End,
            to: 100_000,
        },
    )
    .unwrap();
    assert_eq!(texts(&h)[1].1.end(), 100_000);
    let speed = run(
        &mut h,
        T::SetSpeed {
            clips: vec![id],
            speed: 200,
        },
    );
    assert_eq!(speed, Err(EditError::BadSpeed));
}

#[test]
fn texts_can_be_copied_but_not_onto_a_sound_track() {
    let mut h = history();
    add(&mut h, 0);
    let (track, clip) = texts(&h).remove(0);
    let project = h.current();
    let sound = project
        .tracks
        .iter()
        .find(|t| t.kind == TrackKind::Audio)
        .unwrap()
        .id;
    let item = |track, text| PasteItem {
        track,
        media: Uuid::nil(),
        text,
        offset: 0,
        duration: 50,
        source_in: Ticks(0),
        sound: 0,
        speed: 100,
        link: None,
        transform: clip.transform.clone(),
        effects: vec![],
        transitions: Default::default(),
        volume: ve_core::timeline::full_volume(),
    };
    let paste = |item| T::Paste {
        items: vec![item],
        at: 500,
        insert: false,
    };
    run(
        &mut h,
        paste(item(project.tracks[track].id, clip.text.clone())),
    )
    .unwrap();
    assert_eq!(texts(&h)[1].1.text, clip.text);
    let wrong = run(&mut h, paste(item(sound, clip.text.clone())));
    assert_eq!(wrong, Err(EditError::WrongTrack));
    let long = Box::new(Text {
        content: "ก".repeat(MAX_CHARS + 1),
        ..Text::default()
    });
    let bad = run(&mut h, paste(item(project.tracks[track].id, Some(long))));
    assert_eq!(bad, Err(EditError::WrongTrack));
}

#[test]
fn project_settings_keep_the_look() {
    let mut h = history();
    add(&mut h, 0);
    let mut settings = h.current().settings.clone();
    (settings.width, settings.height) = (3840, 2160);
    settings.frame_rate = FrameRate { num: 60, den: 1 };
    h.apply(Command::ChangeSettings(settings)).unwrap();
    let (_, clip) = texts(&h).remove(0);
    let text = clip.text.as_ref().unwrap();
    assert_eq!(
        (clip.duration, text.size, text.enter_duration),
        (300, 192.0, 30)
    );
    assert_eq!(clip.transform.param(ParamKind::X).value, 20.0);
    assert_eq!(clip.transform.param(ParamKind::Y).value, -40.0);
}
