//! การเคลื่อนไหวที่เก็บไว้ใช้ซ้ำ และการแก้ Keyframe หลายตัวพร้อมกัน
#![allow(clippy::unwrap_used)]

use proptest::prelude::*;
use uuid::Uuid;
use ve_core::effect::EffectKind;
use ve_core::media::*;
use ve_core::motion::{KeyRef, KeyTarget, Motion, Placement};
use ve_core::timeline::Clip;
use ve_core::transform::{Interpolation, ParamKind};
use ve_core::{Command, EditError, History, Project, Settings, TimelineCommand as T};

fn settings(width: u32, height: u32, fps: u32) -> Settings {
    Settings {
        width,
        height,
        frame_rate: FrameRate { num: fps, den: 1 },
        sample_rate: 48_000,
    }
}

/// โปรเจกต์ที่มีภาพนิ่งหนึ่งคลิป ยาว `frames` เริ่มที่เฟรม 10
fn still(settings: Settings, frames: i64) -> (History, Uuid) {
    let media = MediaRef {
        id: Uuid::new_v4(),
        path: "a.png".into(),
        size_bytes: 0,
        fingerprint: String::new(),
        info: MediaInfo {
            kind: MediaKind::Image,
            container: String::new(),
            duration: None,
            video: Some(VideoInfo {
                codec: String::new(),
                width: 2,
                height: 2,
                frame_rate: None,
                pixel_format: String::new(),
            }),
            audio: None,
            more_audio: None,
        },
    };
    let mut project = Project::new("t".into(), settings).unwrap();
    project.media = vec![media.clone()];
    let mut h = History::opened(project);
    let place = T::Place {
        media: vec![media.id],
        at: Some(10),
        track: None,
        mode: None,
    };
    run(&mut h, place).unwrap();
    let id = h.current().tracks[0].clips[0].id;
    let trim = T::Trim {
        clip: id,
        edge: ve_core::edit::Edge::End,
        to: 10 + frames,
    };
    let _ = run(&mut h, trim);
    assert_eq!(clip(&h, id).duration, frames);
    (h, id)
}

fn run(h: &mut History, command: T) -> Result<(), EditError> {
    let result = h.apply(Command::Timeline(command));
    assert_eq!(h.current().check_timeline(), Ok(()));
    result
}

fn clip(h: &History, id: Uuid) -> Clip {
    h.current().find_clip(id).unwrap().clone()
}

/// Keyframe แบบเส้นตรงตามรายการ (เฟรมในคลิป, ค่า)
fn animate(h: &mut History, id: Uuid, param: ParamKind, keys: &[(i64, f64)]) {
    for &(frame, value) in keys {
        let frame = frame + 10;
        let clips = vec![id];
        run(
            h,
            T::ToggleKeyframe {
                clips: clips.clone(),
                param,
                frame,
            },
        )
        .unwrap();
        let _ = run(
            h,
            T::SetParam {
                clips,
                param,
                value,
                frame,
            },
        );
    }
}

fn keys(h: &History, id: Uuid, param: ParamKind) -> Vec<(i64, f64)> {
    let clip = clip(h, id);
    let keys = &clip.transform.param(param).keyframes;
    keys.iter().map(|k| (k.frame, k.value)).collect()
}

fn apply(h: &mut History, id: Uuid, motion: &Motion, placement: Placement, keep_place: bool) {
    let command = T::ApplyEffects {
        clips: vec![id],
        effects: vec![],
        replace: true,
        motion: Some(motion.clone()),
        placement,
        keep_place,
    };
    run(h, command).unwrap();
}

/// เลื่อนเข้าจากซ้ายใน 20 เฟรม เริ่มหลังต้นคลิป 5 เฟรม ในคลิปยาว 61 เฟรม
fn slide() -> Motion {
    let (mut h, id) = still(settings(1920, 1080, 30), 61);
    animate(&mut h, id, ParamKind::X, &[(5, -1920.0), (25, 0.0)]);
    Motion::of(&clip(&h, id), &h.current().settings)
}

#[test]
fn a_motion_lands_where_it_is_asked_to() {
    let motion = slide();
    assert_eq!(motion.params.len(), 1, "only what moves is kept");
    for (placement, frames) in [
        (Placement::Start, (5, 25)),
        (Placement::End, (100, 120)),
        (Placement::Stretch, (10, 50)),
        (Placement::Playhead { frame: 40 }, (30, 50)),
        (Placement::Playhead { frame: 5000 }, (120, 140)),
        (Placement::Playhead { frame: 0 }, (0, 20)),
    ] {
        let (mut h, id) = still(settings(1920, 1080, 30), 121);
        apply(&mut h, id, &motion, placement, true);
        let expected = [(frames.0, -1920.0), (frames.1, 0.0)];
        assert_eq!(keys(&h, id, ParamKind::X), expected, "{placement:?}");
        assert!(h.undo());
        assert!(clip(&h, id).transform.is_default());
    }
}

#[test]
fn a_motion_keeps_its_time_and_distance_in_another_project() {
    let (mut h, id) = still(settings(1280, 720, 60), 300);
    apply(&mut h, id, &slide(), Placement::Start, true);
    assert_eq!(keys(&h, id, ParamKind::X), [(10, -1280.0), (50, 0.0)]);
}

#[test]
fn a_placed_picture_moves_around_its_own_place() {
    let set = |h: &mut History, id, param, value| {
        let clips = vec![id];
        let frame = 10;
        run(
            h,
            T::SetParam {
                clips,
                param,
                value,
                frame,
            },
        )
        .unwrap();
    };
    let (mut h, id) = still(settings(1920, 1080, 30), 61);
    set(&mut h, id, ParamKind::X, 500.0);
    apply(&mut h, id, &slide(), Placement::Start, true);
    let own = [(5, -1420.0), (25, 500.0)];
    assert_eq!(keys(&h, id, ParamKind::X), own);
    // ใช้ซ้ำแล้วไม่เลื่อนสะสม
    let again = Motion::of(&clip(&h, id), &h.current().settings);
    apply(&mut h, id, &slide(), Placement::End, true);
    apply(&mut h, id, &again, Placement::Start, true);
    assert_eq!(keys(&h, id, ParamKind::X), own);
    apply(&mut h, id, &slide(), Placement::Start, false);
    assert_eq!(keys(&h, id, ParamKind::X), [(5, -1920.0), (25, 0.0)]);

    // ขนาดคูณกัน: ซูม 100 → 120 บนภาพเล็ก 40% ได้ 40 → 48
    let (mut from, source) = still(settings(1920, 1080, 30), 61);
    let zoom = [(0, 100.0), (60, 120.0)];
    animate(&mut from, source, ParamKind::Scale, &zoom);
    let zoom = Motion::of(&clip(&from, source), &from.current().settings);
    set(&mut h, id, ParamKind::Scale, 40.0);
    apply(&mut h, id, &zoom, Placement::Start, true);
    assert_eq!(keys(&h, id, ParamKind::Scale), [(0, 40.0), (60, 48.0)]);
    assert_eq!(clip(&h, id).transform.scale.value, 40.0);
    let once = clip(&h, id);
    let again = T::ApplyEffects {
        clips: vec![id],
        effects: vec![],
        replace: true,
        motion: Some(zoom),
        placement: Placement::Start,
        keep_place: true,
    };
    let _ = run(&mut h, again);
    assert_eq!(clip(&h, id), once, "the picture does not grow");
}

#[test]
fn a_motion_leaves_effects_alone_and_effects_follow_the_placement() {
    let (mut h, id) = still(settings(1920, 1080, 30), 61);
    let clips = vec![id];
    run(
        &mut h,
        T::AddEffect {
            clips: clips.clone(),
            kind: EffectKind::Blur,
        },
    )
    .unwrap();
    apply(&mut h, id, &slide(), Placement::Start, true);
    let blur = clip(&h, id).effects[0].id;
    for frame in [10, 40] {
        let key = "radius".to_owned();
        run(
            &mut h,
            T::ToggleEffectKeyframe {
                clip: id,
                effect: blur,
                key,
                frame,
            },
        )
        .unwrap();
    }
    let effects = clip(&h, id).effects;
    let motion = Motion::of(&clip(&h, id), &h.current().settings);
    let (mut other, target) = still(settings(1920, 1080, 30), 121);
    let command = T::ApplyEffects {
        clips: vec![target],
        effects,
        replace: true,
        motion: Some(motion),
        placement: Placement::Stretch,
        keep_place: true,
    };
    run(&mut other, command).unwrap();
    let copy = clip(&other, target);
    let frames = copy.effects[0].params["radius"].keyframes.iter();
    assert_eq!(frames.map(|k| k.frame).collect::<Vec<_>>(), [0, 60]);
    assert_eq!(copy.transform.x.keyframes[0].frame, 10);
}

fn x(frame: i64) -> KeyRef {
    KeyRef {
        target: KeyTarget::Transform {
            param: ParamKind::X,
        },
        frame,
    }
}

#[test]
fn several_keyframes_move_together_and_stay_inside_the_clip() {
    let (mut h, id) = still(settings(1920, 1080, 30), 61);
    let all = [(0, 1.0), (10, 2.0), (20, 3.0), (30, 4.0)];
    animate(&mut h, id, ParamKind::X, &all);
    let mut shift = |keys: Vec<KeyRef>, by| run(&mut h, T::MoveKeyframes { clip: id, keys, by });
    shift(vec![x(10), x(20)], 5).unwrap();
    // สองตัวหลังเลื่อนไปสุดคลิป ระยะห่างเท่าเดิม
    shift(vec![x(25), x(30)], 1000).unwrap();
    assert_eq!(shift(vec![x(0)], -5), Err(EditError::NoChange));
    // ทับตัวที่อยู่ปลายทาง
    shift(vec![x(0)], 15).unwrap();
    assert_eq!(
        keys(&h, id, ParamKind::X),
        [(15, 1.0), (55, 3.0), (60, 4.0)]
    );

    let interpolation = Interpolation::EaseInOut;
    let command = T::EaseKeyframes {
        clip: id,
        keys: vec![x(15), x(55)],
        interpolation,
    };
    run(&mut h, command).unwrap();
    let eased = clip(&h, id).transform.x.keyframes;
    assert!(eased[..2].iter().all(|k| k.interpolation == interpolation));
    assert_eq!(eased[2].interpolation, Interpolation::Linear);

    let keys = vec![x(15), x(55), x(60)];
    run(&mut h, T::RemoveKeyframes { clip: id, keys }).unwrap();
    let left = clip(&h, id).transform.x;
    assert_eq!((left.value, left.keyframes.len()), (1.0, 0));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]
    /// ใส่การเคลื่อนไหวใดลงคลิปใดก็ได้ ผลต้องผ่านกฎของ Timeline เสมอ
    #[test]
    fn any_motion_fits_any_clip(
        values in prop::collection::btree_map(-50_i64..400, -90_000.0..90_000.0_f64, 1..6),
        kind in 0..ParamKind::ALL.len(), length in 1_i64..500, place in 0..4_u8,
        at in -10_i64..600, keep_place: bool, base in -3000.0..3000.0_f64, moves in prop::collection::vec((0..6_usize, -700_i64..700), 0..5),
    ) {
        let kind = ParamKind::ALL[kind];
        let (mut h, id) = still(settings(1080, 1920, 24), length);
        let _ = run(&mut h, T::SetParam { clips: vec![id], param: kind, value: base, frame: 10 });
        let mut motion = slide();
        let range = kind.range();
        let mut param = ve_core::transform::Param::new(kind.default_value());
        for (frame, value) in values {
            param.toggle_at(frame);
            param.set_at(frame, value.clamp(*range.start(), *range.end()));
        }
        motion.params = [(kind, param)].into();
        prop_assert!(motion.check());
        let placement = [Placement::Start, Placement::End, Placement::Stretch, Placement::Playhead { frame: at }][usize::from(place)];
        apply(&mut h, id, &motion, placement, keep_place);
        for (index, by) in moves {
            let frames = keys(&h, id, kind);
            let frame = frames[index % frames.len()].0;
            let key = KeyRef { target: KeyTarget::Transform { param: kind }, frame };
            let _ = run(&mut h, T::MoveKeyframes { clip: id, keys: vec![key], by });
        }
    }
}
