//! ไฟล์ที่มีเสียงหลายแทร็ก: วางตาม track ที่รออยู่ เลือกแทร็ก แยก และรวมคืน
#![allow(clippy::unwrap_used)]

use uuid::Uuid;
use ve_core::edit::{Edge, PlaceMode};
use ve_core::media::*;
use ve_core::timeline::{Clip, TrackKind};
use ve_core::{Command, EditError, History, Project, Settings, TimelineCommand as T};

const FPS30: FrameRate = FrameRate { num: 30, den: 1 };
/// วิดีโอ 100 เฟรมมีเสียง 3 แทร็ก
const RECORDING: usize = 0;
/// เพลง 300 เฟรม แทร็กเดียว
const MUSIC: usize = 1;

fn media(video: bool, sounds: usize, frames: i64) -> MediaRef {
    let sound = AudioInfo {
        codec: String::new(),
        sample_rate: 48_000,
        channels: 2,
        title: None,
    };
    let id = Uuid::new_v4();
    MediaRef {
        id,
        path: id.to_string().into(),
        size_bytes: 0,
        fingerprint: String::new(),
        info: MediaInfo {
            kind: if video {
                MediaKind::Video
            } else {
                MediaKind::Audio
            },
            container: String::new(),
            duration: Some(FPS30.ticks(frames)),
            video: video.then(|| VideoInfo {
                codec: String::new(),
                width: 2,
                height: 2,
                frame_rate: None,
                pixel_format: String::new(),
            }),
            audio: Some(sound.clone()),
            more_audio: Some(vec![sound; sounds - 1]),
        },
    }
}

fn history(audio_tracks: usize) -> History {
    let settings = Settings {
        width: 1920,
        height: 1080,
        frame_rate: FPS30,
        sample_rate: 48_000,
    };
    let mut project = Project::new("t".into(), settings).unwrap();
    project.media = vec![media(true, 3, 100), media(false, 1, 300)];
    let mut h = History::opened(project);
    for _ in 1..audio_tracks {
        run(
            &mut h,
            T::AddTrack {
                kind: TrackKind::Audio,
            },
        );
    }
    h
}

fn attempt(h: &mut History, command: T) -> Result<(), EditError> {
    let result = h.apply(Command::Timeline(command));
    assert_eq!(h.current().check_timeline(), Ok(()));
    result
}

fn run(h: &mut History, command: T) {
    attempt(h, command).unwrap();
}

fn place(h: &mut History, which: usize, at: i64, track: usize, mode: Option<PlaceMode>) {
    let project = h.current();
    let command = T::Place {
        media: vec![project.media[which].id],
        at: Some(at),
        track: Some(project.tracks[track].id),
        mode,
    };
    run(h, command);
}

/// (เริ่ม, จบ, แทร็กเสียงในไฟล์) ของ track ลำดับนั้น 0 คือภาพ
fn row(h: &History, track: usize) -> Vec<(i64, i64, u32)> {
    let clips = &h.current().tracks[track].clips;
    clips.iter().map(|c| (c.start, c.end(), c.sound)).collect()
}

fn clip(h: &History, track: usize, nth: usize) -> Clip {
    h.current().tracks[track].clips[nth].clone()
}

/// ทุกคลิปที่ลิงก์กับคลิปนี้
fn linked(h: &History, id: Uuid) -> usize {
    let project = h.current();
    let link = project.find_clip(id).unwrap().link;
    let clips = project.tracks.iter().flat_map(|t| &t.clips);
    clips.filter(|c| link.is_some() && c.link == link).count()
}

#[test]
fn sounds_fill_the_tracks_that_are_waiting() {
    for (waiting, expected) in [(1, 1), (2, 2), (3, 3), (5, 3)] {
        let mut h = history(waiting);
        place(&mut h, RECORDING, 0, 0, None);
        for track in 1..=waiting {
            let sound = track as u32 - 1;
            let clips = if track <= expected {
                vec![(0, 100, sound)]
            } else {
                vec![]
            };
            assert_eq!(row(&h, track), clips, "{waiting} tracks");
        }
        assert_eq!(linked(&h, clip(&h, 0, 0).id), expected + 1);
    }
}

#[test]
fn a_second_recording_goes_between_with_all_its_sounds() {
    let mut h = history(3);
    place(&mut h, RECORDING, 0, 0, None);
    place(&mut h, RECORDING, 100, 0, None);
    // ปล่อยบนครึ่งแรกของคลิปที่สอง จึงแทรกตรงกลาง
    place(&mut h, RECORDING, 120, 0, None);
    for track in 1..=3 {
        let sound = track as u32 - 1;
        let expected = [(0, 100, sound), (100, 200, sound), (200, 300, sound)];
        assert_eq!(row(&h, track), expected);
    }
}

#[test]
fn music_on_a_waiting_track_is_left_alone() {
    for mode in [None, Some(PlaceMode::Overwrite)] {
        let mut h = history(3);
        place(&mut h, MUSIC, 0, 2, None);
        place(&mut h, RECORDING, 50, 0, mode);
        assert_eq!(row(&h, 0), [(50, 150, 0)]);
        assert_eq!(row(&h, 1), [(50, 150, 0)]);
        assert_eq!(row(&h, 2), [(0, 300, 0)], "the music");
        assert_eq!(row(&h, 3), [(50, 150, 1)]);
    }
    // วางทับคลิปเดิมที่มีเสียงครบ เสียงเดิมถูกแทนทั้งหมด
    let mut h = history(3);
    place(&mut h, RECORDING, 0, 0, None);
    place(&mut h, RECORDING, 0, 0, Some(PlaceMode::Overwrite));
    for track in 1..=3 {
        assert_eq!(row(&h, track), [(0, 100, track as u32 - 1)]);
    }
    // แทรกแล้วทุก track ขยับพร้อมกัน
    place(&mut h, RECORDING, 40, 0, Some(PlaceMode::Insert));
    for track in 1..=3 {
        let sound = track as u32 - 1;
        let expected = [(0, 40, sound), (40, 140, sound), (140, 200, sound)];
        assert_eq!(row(&h, track), expected);
    }
}

#[test]
fn the_sounds_of_a_clip_can_be_chosen() {
    let mut h = history(1);
    place(&mut h, RECORDING, 0, 0, None);
    let picture = clip(&h, 0, 0).id;
    let choose = |h: &mut History, id, sounds: &[u32]| {
        let sounds = sounds.to_vec();
        attempt(h, T::SetSounds { clip: id, sounds })
    };
    // track ไม่พอ จึงเพิ่มให้
    choose(&mut h, picture, &[0, 1, 2]).unwrap();
    assert_eq!(h.current().tracks.len(), 4);
    for track in 1..=3 {
        assert_eq!(row(&h, track), [(0, 100, track as u32 - 1)]);
    }
    assert_eq!(linked(&h, picture), 4);

    // เอาออกหนึ่งแทร็ก แทร็กอื่นยังเป็นคลิปเดิม
    let kept = clip(&h, 3, 0).id;
    choose(&mut h, picture, &[0, 2]).unwrap();
    assert_eq!(row(&h, 2), []);
    assert_eq!(clip(&h, 3, 0).id, kept);
    // เลือกจากคลิปเสียงก็ได้ และใช้ track ที่ว่างอยู่ก่อน
    choose(&mut h, kept, &[0, 1, 2]).unwrap();
    assert_eq!(row(&h, 2), [(0, 100, 1)]);
    assert_eq!(h.current().tracks.len(), 4);

    choose(&mut h, picture, &[]).unwrap();
    assert_eq!(linked(&h, picture), 0);
    assert_eq!(choose(&mut h, picture, &[3]), Err(EditError::NoSuchSound));
    place(&mut h, MUSIC, 200, 1, None);
    let music = clip(&h, 1, 0).id;
    assert_eq!(choose(&mut h, music, &[]), Err(EditError::NoSuchSound));
    h.undo();
    h.undo();
    assert_eq!(linked(&h, picture), 4);
}

#[test]
fn a_new_sound_uses_the_trimmed_range_and_speed() {
    let mut h = history(1);
    place(&mut h, RECORDING, 0, 0, None);
    let picture = clip(&h, 0, 0).id;
    let edge = Edge::Start;
    run(
        &mut h,
        T::Trim {
            clip: picture,
            edge,
            to: 20,
        },
    );
    run(
        &mut h,
        T::SetSpeed {
            clips: vec![picture],
            speed: 200,
        },
    );
    run(
        &mut h,
        T::SetSounds {
            clip: picture,
            sounds: vec![1],
        },
    );
    assert_eq!(row(&h, 1), [(20, 60, 1)]);
    assert_eq!(clip(&h, 1, 0).source_in, FPS30.ticks(20));
}

#[test]
fn detached_sound_moves_alone_and_joins_again_in_sync() {
    let mut h = history(3);
    place(&mut h, RECORDING, 50, 0, None);
    let picture = clip(&h, 0, 0).id;
    let mic = clip(&h, 2, 0).id;
    run(&mut h, T::Unlink { clips: vec![mic] });
    assert_eq!((linked(&h, mic), linked(&h, picture)), (0, 3));
    run(
        &mut h,
        T::Move {
            clip: mic,
            to: 90,
            track: None,
        },
    );
    assert_eq!(row(&h, 0), [(50, 150, 0)]);
    assert_eq!(row(&h, 2), [(90, 190, 1)]);
    // คลิกที่เสียงหรือที่ภาพก็หาอีกฝั่งเจอ
    for from in [mic, picture] {
        run(&mut h, T::Link { clips: vec![from] });
        assert_eq!(row(&h, 2), [(50, 150, 1)]);
        assert_eq!(linked(&h, picture), 4);
        assert_eq!(clip(&h, 2, 0).id, mic);
        h.undo();
    }
    run(
        &mut h,
        T::Delete {
            clips: vec![picture],
        },
    );
    assert_eq!(row(&h, 2), [(90, 190, 1)], "only the detached sound stays");
    assert_eq!(
        attempt(&mut h, T::Link { clips: vec![mic] }),
        Err(EditError::NothingToLink)
    );
}

#[test]
fn joining_after_only_the_picture_was_split_cuts_the_sound() {
    let mut h = history(1);
    place(&mut h, RECORDING, 0, 0, None);
    let (picture, sound) = (clip(&h, 0, 0).id, clip(&h, 1, 0).id);
    run(
        &mut h,
        T::Unlink {
            clips: vec![picture, sound],
        },
    );
    run(
        &mut h,
        T::Split {
            at: 40,
            clips: vec![picture],
        },
    );
    assert_eq!(row(&h, 1), [(0, 100, 0)]);
    let halves = vec![clip(&h, 0, 0).id, clip(&h, 0, 1).id];
    run(
        &mut h,
        T::Link {
            clips: halves.clone(),
        },
    );
    assert_eq!(row(&h, 1), [(0, 40, 0), (40, 100, 0)]);
    assert!(halves.iter().all(|id| linked(&h, *id) == 2));
    h.undo();
    // รวมเฉพาะครึ่งหลัง เสียงครึ่งแรกยังอยู่ที่เดิมและยังแยกอยู่
    run(
        &mut h,
        T::Link {
            clips: vec![halves[1]],
        },
    );
    assert_eq!(row(&h, 1), [(0, 40, 0), (40, 100, 0)]);
    assert_eq!((linked(&h, halves[0]), linked(&h, halves[1])), (0, 2));
}

#[test]
fn joining_sound_that_was_split_makes_it_whole_unless_something_is_in_the_way() {
    let mut h = history(1);
    place(&mut h, RECORDING, 0, 0, None);
    let (picture, sound) = (clip(&h, 0, 0).id, clip(&h, 1, 0).id);
    run(&mut h, T::Unlink { clips: vec![sound] });
    run(
        &mut h,
        T::Split {
            at: 40,
            clips: vec![sound],
        },
    );
    run(
        &mut h,
        T::Link {
            clips: vec![picture],
        },
    );
    assert_eq!(row(&h, 1), [(0, 100, 0)]);
    h.undo();
    let second = clip(&h, 1, 1).id;
    run(
        &mut h,
        T::Delete {
            clips: vec![second],
        },
    );
    place(&mut h, MUSIC, 60, 1, None);
    let link = T::Link {
        clips: vec![picture],
    };
    assert_eq!(attempt(&mut h, link), Err(EditError::SoundBlocked));
}

#[test]
fn moving_a_sound_onto_its_sibling_swaps_them() {
    let mut h = history(3);
    place(&mut h, RECORDING, 0, 0, None);
    let first = clip(&h, 1, 0).id;
    let track = Some(h.current().tracks[3].id);
    run(
        &mut h,
        T::Move {
            clip: first,
            to: 0,
            track,
        },
    );
    assert_eq!(row(&h, 1), [(0, 100, 2)]);
    assert_eq!(row(&h, 3), [(0, 100, 0)]);
}

#[test]
fn a_replacement_file_needs_as_many_sounds() {
    let mut h = history(3);
    place(&mut h, RECORDING, 0, 0, None);
    let used = h.current().media[RECORDING].clone();
    let relink = |sounds| MediaRef {
        id: used.id,
        ..media(true, sounds, 100)
    };
    let fewer = h.apply(Command::Relink(vec![relink(2)]));
    assert_eq!(fewer, Err(EditError::DoesNotFit(used.id)));
    h.apply(Command::Relink(vec![relink(3)])).unwrap();
}
