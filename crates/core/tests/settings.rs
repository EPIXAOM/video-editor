//! เปลี่ยนค่าโปรเจกต์และชี้ไฟล์ใหม่ โดยงานที่ตัดไว้ต้องไม่เสีย
#![allow(clippy::unwrap_used)]

use proptest::prelude::*;
use uuid::Uuid;
use ve_core::media::*;
use ve_core::{Command, EditError, History, Project, Settings, Ticks, TimelineCommand as T};

const RATES: [(u32, u32); 6] = [
    (24_000, 1001),
    (24, 1),
    (25, 1),
    (30, 1),
    (30_000, 1001),
    (60, 1),
];

fn settings(rate: (u32, u32)) -> Settings {
    Settings {
        width: 1920,
        height: 1080,
        frame_rate: FrameRate {
            num: rate.0,
            den: rate.1,
        },
        sample_rate: 48_000,
    }
}

fn video(seconds: i64) -> MediaRef {
    let id = Uuid::new_v4();
    MediaRef {
        id,
        path: format!("C:/old/{id}.mp4").into(),
        size_bytes: 1,
        fingerprint: "a".into(),
        info: MediaInfo {
            kind: MediaKind::Video,
            container: String::new(),
            duration: Some(Ticks(seconds * Ticks::PER_SECOND)),
            video: Some(VideoInfo {
                codec: String::new(),
                width: 2,
                height: 2,
                frame_rate: None,
                pixel_format: String::new(),
            }),
            audio: Some(AudioInfo {
                codec: String::new(),
                sample_rate: 48_000,
                channels: 2,
                title: None,
            }),
            more_audio: None,
        },
    }
}

/// วิดีโอ 10 วินาทีสองไฟล์ต่อกัน
fn history(rate: (u32, u32)) -> History {
    let mut project = Project::new("t".into(), settings(rate)).unwrap();
    project.media = vec![video(10), video(10)];
    let media = project.media.iter().map(|m| m.id).collect();
    let mut h = History::opened(project);
    h.apply(Command::Timeline(T::Place {
        media,
        at: None,
        track: None,
        mode: None,
    }))
    .unwrap();
    h
}

#[test]
fn a_new_frame_rate_keeps_the_timing_and_undoes_in_one_step() {
    let mut h = history((30, 1));
    h.apply(Command::Timeline(T::Split {
        at: 100,
        clips: vec![],
    }))
    .unwrap();
    let before = h.current();
    h.apply(Command::ChangeSettings(settings((60, 1)))).unwrap();
    let after = h.current();
    let ranges: Vec<_> = after.tracks[1]
        .clips
        .iter()
        .map(|c| (c.start, c.end()))
        .collect();
    assert_eq!(ranges, [(0, 200), (200, 600), (600, 1200)]);
    let source = after.tracks[0].clips[1].source_in;
    assert_eq!(source, before.tracks[0].clips[1].source_in);
    h.undo();
    assert_eq!(h.current(), before);
}

#[test]
fn bad_settings_are_refused() {
    let mut h = history((30, 1));
    let mut odd = settings((30, 1));
    odd.width = 1921;
    let result = h.apply(Command::ChangeSettings(odd));
    assert!(matches!(result, Err(EditError::BadSettings(_))));
}

#[test]
fn relinking_changes_the_file_but_not_the_cuts() {
    let mut h = history((30, 1));
    let old = h.current().media[0].clone();
    let mut moved = old.clone();
    moved.path = "D:/new/a.mp4".into();
    h.apply(Command::Relink(vec![moved.clone()])).unwrap();
    assert_eq!(h.current().media[0], moved);

    let mut short = video(3);
    short.id = old.id;
    let before = h.current();
    let result = h.apply(Command::Relink(vec![short]));
    assert_eq!(result, Err(EditError::DoesNotFit(old.id)));
    let mut silent = old.clone();
    silent.info.audio = None;
    let result = h.apply(Command::Relink(vec![silent]));
    assert_eq!(result, Err(EditError::DoesNotFit(old.id)));
    assert_eq!(h.current(), before);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(500))]
    #[test]
    fn any_change_of_rate_keeps_every_clip_in_place(
        cuts in prop::collection::vec(1_i64..600, 0..12),
        removed in 0_usize..12,
        rates in prop::collection::vec(0_usize..RATES.len(), 1..4),
    ) {
        let mut h = history((30, 1));
        for at in cuts {
            let _ = h.apply(Command::Timeline(T::Split { at, clips: vec![] }));
        }
        let clips = &h.current().tracks[0].clips;
        let clip = clips[removed % clips.len()].id;
        let _ = h.apply(Command::Timeline(T::Delete { clips: vec![clip] }));
        for rate in rates {
            let before = h.current();
            let _ = h.apply(Command::ChangeSettings(settings(RATES[rate])));
            let after = h.current();
            prop_assert_eq!(after.check_timeline(), Ok(()));
            let (old, new) = (before.settings.frame_rate, after.settings.frame_rate);
            let frame = new.ticks(1).0;
            for (a, b) in before.tracks[0].clips.iter().zip(&after.tracks[0].clips) {
                prop_assert_eq!(a.id, b.id);
                // คลิปที่สั้นมากอาจถูกดันออกได้ แต่คลิปปกติเลื่อนไม่เกินครึ่งเฟรม
                let long = before.tracks[0].clips.iter().all(|c| old.ticks(c.duration).0 > 2 * frame);
                let moved = (old.ticks(a.start).0 - new.ticks(b.start).0).abs();
                prop_assert!(!long || moved <= frame / 2 + 1, "moved {} of {}", moved, frame);
            }
        }
    }
}

#[test]
fn adding_and_placing_together_is_one_undo_step() {
    let mut h = history((30, 1));
    let before = h.current();
    let item = video(2);
    let place = T::Place {
        media: vec![item.id],
        at: None,
        track: None,
        mode: None,
    };
    let batch = Command::Batch(vec![
        Command::AddMedia(vec![item]),
        Command::Timeline(place),
    ]);
    h.apply(batch).unwrap();
    assert_eq!((h.current().media.len(), h.current().end()), (3, 660));
    h.undo();
    assert_eq!(h.current(), before);
}
