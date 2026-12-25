#![allow(clippy::unwrap_used)]

use proptest::prelude::*;
use uuid::Uuid;
use ve_core::audio::{Filter, FilterKind};
use ve_core::edit::Edge;
use ve_core::effect::{Effect, EffectKind, INTENSITY};
use ve_core::media::*;
use ve_core::motion::Placement;
use ve_core::timeline::{Clip, TrackKind};
use ve_core::transform::{Interpolation, ParamKind, Transform};
use ve_core::transition::TransitionKind;
use ve_core::{Command, EditError, History, Project, Settings, Ticks, TimelineCommand as T};

const AV: usize = 0;
const SOUND: usize = 1;
const STILL: usize = 2;
const RECORDING: usize = 4;

fn media(kind: MediaKind, frames: i64, rate: FrameRate, audio: bool) -> MediaRef {
    let video = VideoInfo {
        codec: String::new(),
        width: 2,
        height: 2,
        frame_rate: None,
        pixel_format: String::new(),
    };
    let audio_info = AudioInfo {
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
            kind,
            container: String::new(),
            duration: (kind != MediaKind::Image).then(|| rate.ticks(frames)),
            video: (kind != MediaKind::Audio).then_some(video),
            audio: audio.then_some(audio_info),
            more_audio: None,
        },
    }
}

fn history(rate: FrameRate) -> History {
    let settings = Settings {
        width: 1920,
        height: 1080,
        frame_rate: rate,
        sample_rate: 48_000,
    };
    let mut project = Project::new("t".into(), settings).unwrap();
    project.media = vec![
        media(MediaKind::Video, 100, rate, true),
        media(MediaKind::Audio, 70, rate, true),
        media(MediaKind::Image, 0, rate, false),
        media(MediaKind::Video, 40, rate, false),
        media(MediaKind::Video, 90, rate, true),
    ];
    // ไฟล์จากโปรแกรมอัดจอที่แยกเสียงเกม ไมค์ และเพลง
    let first = project.media[RECORDING].info.audio.clone().unwrap();
    project.media[RECORDING].info.more_audio = Some(vec![first; 2]);
    History::opened(project)
}

const FPS30: FrameRate = FrameRate { num: 30, den: 1 };

fn run(h: &mut History, command: T) -> Result<(), EditError> {
    h.apply(Command::Timeline(command))
}

fn place(h: &mut History, which: usize, at: Option<i64>) {
    let media = vec![h.current().media[which].id];
    run(
        h,
        T::Place {
            media,
            at,
            track: None,
            mode: None,
        },
    )
    .unwrap();
}

fn clips(h: &History, kind: TrackKind) -> Vec<Clip> {
    let project = h.current();
    let track = project.tracks.iter().find(|t| t.kind == kind);
    track.unwrap().clips.clone()
}

/// (เริ่ม, จบ, เฟรมแรกของต้นฉบับ)
fn ranges(h: &History, kind: TrackKind) -> Vec<(i64, i64, i64)> {
    let in_frames = |c: &Clip| FPS30.frames(c.source_in);
    clips(h, kind)
        .iter()
        .map(|c| (c.start, c.end(), in_frames(c)))
        .collect()
}

const V: TrackKind = TrackKind::Visual;
const A: TrackKind = TrackKind::Audio;

#[test]
fn placing_appends_and_links_picture_with_sound() {
    let mut h = history(FPS30);
    place(&mut h, AV, None);
    place(&mut h, STILL, None);
    assert_eq!(ranges(&h, V), [(0, 100, 0), (100, 250, 0)]);
    assert_eq!(ranges(&h, A), [(0, 100, 0)]);
    assert_eq!(clips(&h, V)[0].link, clips(&h, A)[0].link);
    assert!(clips(&h, V)[0].link.is_some());
    assert!(clips(&h, V)[1].link.is_none());
}

#[test]
fn cutting_out_the_middle_and_closing_the_gap() {
    let mut h = history(FPS30);
    place(&mut h, AV, None);
    run(
        &mut h,
        T::Split {
            at: 30,
            clips: vec![],
        },
    )
    .unwrap();
    run(
        &mut h,
        T::Split {
            at: 60,
            clips: vec![],
        },
    )
    .unwrap();
    assert_eq!(ranges(&h, V), [(0, 30, 0), (30, 60, 30), (60, 100, 60)]);
    assert_eq!(ranges(&h, A), ranges(&h, V));
    let middle = clips(&h, A)[1].id;
    run(
        &mut h,
        T::Delete {
            clips: vec![middle],
        },
    )
    .unwrap();
    assert_eq!(ranges(&h, V), [(0, 30, 0), (60, 100, 60)]);
    run(&mut h, T::CloseGaps).unwrap();
    assert_eq!(ranges(&h, V), [(0, 30, 0), (30, 70, 60)]);
    assert_eq!(ranges(&h, A), ranges(&h, V));
}

#[test]
fn trim_stops_at_the_source_and_at_neighbours() {
    let mut h = history(FPS30);
    place(&mut h, AV, Some(10));
    let id = clips(&h, V)[0].id;
    let trim = |edge, to| T::Trim { clip: id, edge, to };
    assert_eq!(
        run(&mut h, trim(Edge::Start, -50)),
        Err(EditError::NoChange)
    );
    run(&mut h, trim(Edge::Start, 40)).unwrap();
    assert_eq!(ranges(&h, V), [(40, 110, 30)]);
    run(&mut h, trim(Edge::Start, 0)).unwrap();
    assert_eq!(ranges(&h, V), [(10, 110, 0)]);
    run(&mut h, trim(Edge::End, 50)).unwrap();
    place(&mut h, STILL, Some(60));
    run(&mut h, trim(Edge::End, 999)).unwrap();
    assert_eq!(ranges(&h, V)[0], (10, 60, 0));
    assert_eq!(ranges(&h, A), [(10, 60, 0)]);
    run(&mut h, trim(Edge::End, -5)).unwrap();
    assert_eq!(ranges(&h, V)[0], (10, 11, 0));
}

#[test]
fn dropping_onto_a_clip_reorders() {
    let mut h = history(FPS30);
    place(&mut h, AV, None);
    place(&mut h, STILL, None);
    let still = clips(&h, V)[1].id;
    run(
        &mut h,
        T::Move {
            clip: still,
            to: 20,
            track: None,
        },
    )
    .unwrap();
    assert_eq!(ranges(&h, V), [(0, 150, 0), (150, 250, 0)]);
    assert_eq!(ranges(&h, A), [(150, 250, 0)]);
    assert_eq!(clips(&h, V)[0].id, still);
    // ขอบหน้าต้องเลยกึ่งกลางของคลิปถัดไป (200) ก่อนจึงสลับ
    let nearly = T::Move {
        clip: still,
        to: 50,
        track: None,
    };
    assert_eq!(run(&mut h, nearly), Err(EditError::NoChange));
    run(
        &mut h,
        T::Move {
            clip: still,
            to: 51,
            track: None,
        },
    )
    .unwrap();
    assert_eq!(ranges(&h, V), [(0, 100, 0), (100, 250, 0)]);
    // ที่ว่าง: ไม่ขยับคลิปอื่น
    run(
        &mut h,
        T::Move {
            clip: still,
            to: 400,
            track: None,
        },
    )
    .unwrap();
    assert_eq!(ranges(&h, V), [(0, 100, 0), (400, 550, 0)]);
}

#[test]
fn used_media_cannot_be_removed() {
    let mut h = history(FPS30);
    place(&mut h, SOUND, None);
    let id = h.current().media[SOUND].id;
    let result = h.apply(Command::RemoveMedia(vec![id]));
    assert_eq!(result, Err(EditError::MediaInUse(id)));
}

#[test]
fn sample_positions_never_drift() {
    let rate = FrameRate {
        num: 30_000,
        den: 1001,
    };
    // 10 นาทีที่ 29.97 fps
    assert_eq!(rate.samples(17_982, 48_000), 28_799_971);
    assert_eq!(rate.frames(rate.ticks(17_982)), 17_982);
    assert_eq!(rate.frames(Ticks(rate.ticks(5).0 - 1)), 4);
}

#[derive(Debug, Clone)]
enum Step {
    Sounds(usize, u32),
    Unlink(usize, usize),
    Link(usize, usize),
    Place(usize, Option<i64>),
    Move(usize, i64),
    Trim(usize, bool, i64),
    Split(i64, Option<usize>),
    Delete(usize),
    CloseGaps,
    AddTrack(bool),
    RemoveTrack(usize),
    Lock(usize, bool),
    MoveTo(usize, i64, usize),
    RippleDelete(usize),
    RippleTrim(usize, bool, i64),
    MoveMany(usize, usize, i64),
    PlaceMode(usize, i64, bool),
    Copy(usize, i64, bool),
    Speed(usize, u32),
    Param(usize, usize, f64, i64),
    Key(usize, usize, i64),
    AddEffect(usize, usize),
    EffectParam(usize, usize, usize, f64, i64),
    EffectKey(usize, usize, usize, i64),
    MoveEffect(usize, usize, u32),
    RemoveEffect(usize, usize),
    Curve(usize, usize, Vec<[f64; 2]>),
    CopyGrade(usize, usize),
    Transition(usize, bool, usize, Option<i64>),
    TransitionLength(usize, bool, i64),
    RemoveTransition(usize, bool),
    Volume(usize, f64, i64),
    VolumeKey(usize, i64),
    Mix(usize, f32, f32, f32),
    AddFilter(usize, usize),
    FilterParam(usize, usize, usize, f64),
    MoveFilter(usize, usize, u32),
    RemoveFilter(usize, usize),
    Chain(usize, usize, bool),
    AddText(i64),
    SetText(usize, bool, i64),
    Undo,
    Redo,
}

fn step() -> impl Strategy<Value = Step> {
    let at = -20..600_i64;
    prop_oneof![
        5 => (0..5_usize, prop::option::of(at.clone())).prop_map(|(m, a)| Step::Place(m, a)),
        3 => (any::<usize>(), 0..8_u32).prop_map(|(c, s)| Step::Sounds(c, s)),
        3 => (any::<usize>(), any::<usize>()).prop_map(|(a, b)| Step::Unlink(a, b)),
        4 => (any::<usize>(), any::<usize>()).prop_map(|(a, b)| Step::Link(a, b)),
        4 => (any::<usize>(), at.clone()).prop_map(|(c, a)| Step::Move(c, a)),
        4 => (any::<usize>(), any::<bool>(), at.clone()).prop_map(|(c, e, a)| Step::Trim(c, e, a)),
        3 => (at.clone(), prop::option::of(any::<usize>())).prop_map(|(a, c)| Step::Split(a, c)),
        2 => any::<usize>().prop_map(Step::Delete),
        1 => Just(Step::CloseGaps),
        1 => any::<bool>().prop_map(Step::AddTrack),
        1 => any::<usize>().prop_map(Step::RemoveTrack),
        2 => (any::<usize>(), any::<bool>()).prop_map(|(t, l)| Step::Lock(t, l)),
        2 => (any::<usize>(), 0..600_i64, any::<usize>()).prop_map(|(c, a, t)| Step::MoveTo(c, a, t)),
        2 => any::<usize>().prop_map(Step::RippleDelete),
        3 => (any::<usize>(), any::<bool>(), at.clone()).prop_map(|(c, e, a)| Step::RippleTrim(c, e, a)),
        2 => (any::<usize>(), any::<usize>(), -300..300_i64).prop_map(|(a, b, by)| Step::MoveMany(a, b, by)),
        3 => (0..5_usize, 0..600_i64, any::<bool>()).prop_map(|(m, a, i)| Step::PlaceMode(m, a, i)),
        2 => (any::<usize>(), 0..600_i64, any::<bool>()).prop_map(|(c, a, i)| Step::Copy(c, a, i)),
        3 => (any::<usize>(), prop::sample::select(vec![5_u32, 10, 25, 50, 67, 100, 150, 200, 333, 1000, 1001]))
            .prop_map(|(c, s)| Step::Speed(c, s)),
        2 => (any::<usize>(), 0..9_usize, -200.0..1200.0_f64, at.clone()).prop_map(|(c, k, v, a)| Step::Param(c, k, v, a)),
        2 => (any::<usize>(), 0..9_usize, at.clone()).prop_map(|(c, k, a)| Step::Key(c, k, a)),
        2 => (any::<usize>(), 0..EffectKind::ALL.len()).prop_map(|(c, k)| Step::AddEffect(c, k)),
        2 => (any::<usize>(), any::<usize>(), any::<usize>(), -500.0..2500.0_f64, at.clone())
            .prop_map(|(c, e, k, v, a)| Step::EffectParam(c, e, k, v, a)),
        1 => (any::<usize>(), any::<usize>(), any::<usize>(), at.clone()).prop_map(|(c, e, k, a)| Step::EffectKey(c, e, k, a)),
        1 => (any::<usize>(), any::<usize>(), 0..5_u32).prop_map(|(c, e, t)| Step::MoveEffect(c, e, t)),
        1 => (any::<usize>(), any::<usize>()).prop_map(|(c, e)| Step::RemoveEffect(c, e)),
        // จุดสุ่มจึงมีทั้งเส้นที่ใช้ได้และที่ต้องถูกปฏิเสธ
        2 => (any::<usize>(), 0..7_usize, proptest::collection::vec((0.0..1.0_f64, 0.0..1.1_f64), 0..4)).prop_map(|(c, k, mut p)| {
            p.sort_by(|a, b| a.0.total_cmp(&b.0));
            Step::Curve(c, k, p.into_iter().map(|(x, y)| [x, y]).collect())
        }),
        1 => (any::<usize>(), any::<usize>()).prop_map(|(a, b)| Step::CopyGrade(a, b)),
        5 => (any::<usize>(), any::<bool>(), 0..9_usize, prop::option::of(-5..200_i64)).prop_map(|(c, s, k, d)| Step::Transition(c, s, k, d)),
        1 => (any::<usize>(), any::<bool>(), -5..200_i64).prop_map(|(c, s, d)| Step::TransitionLength(c, s, d)),
        1 => (any::<usize>(), any::<bool>()).prop_map(|(c, s)| Step::RemoveTransition(c, s)),
        2 => (any::<usize>(), -90.0..40.0_f64, at.clone()).prop_map(|(c, v, a)| Step::Volume(c, v, a)),
        2 => (any::<usize>(), at.clone()).prop_map(|(c, a)| Step::VolumeKey(c, a)),
        1 => (any::<usize>(), -90.0..40.0_f32, -90.0..90.0_f32, -200.0..200.0_f32).prop_map(|(t, g, i, p)| Step::Mix(t, g, i, p)),
        2 => (any::<usize>(), 0..FilterKind::ALL.len()).prop_map(|(t, k)| Step::AddFilter(t, k)),
        2 => (any::<usize>(), any::<usize>(), any::<usize>(), -100.0..21_000.0_f64).prop_map(|(t, n, k, v)| Step::FilterParam(t, n, k, v)),
        1 => (any::<usize>(), any::<usize>(), 0..9_u32).prop_map(|(t, n, to)| Step::MoveFilter(t, n, to)),
        1 => (any::<usize>(), any::<usize>()).prop_map(|(t, n)| Step::RemoveFilter(t, n)),
        1 => (any::<usize>(), 0..6_usize, any::<bool>()).prop_map(|(t, p, r)| Step::Chain(t, p, r)),
        3 => at.clone().prop_map(Step::AddText),
        1 => (any::<usize>(), any::<bool>(), at.clone()).prop_map(|(c, e, d)| Step::SetText(c, e, d)),
        1 => Just(Step::Undo),
        1 => Just(Step::Redo),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1500, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn random_edits_keep_every_rule_and_undo_completely(
        steps in prop::collection::vec(step(), 1..50),
        rate in prop::sample::select(vec![(30, 1), (30_000, 1001), (24, 1), (7, 1)]),
    ) {
        let mut h = history(FrameRate { num: rate.0, den: rate.1 });
        let original = h.current();
        for step in steps {
            let project = h.current();
            let ids: Vec<_> = project.tracks.iter().flat_map(|t| &t.clips).map(|c| c.id).collect();
            let pick = |n: usize| ids.get(n % ids.len().max(1)).copied().unwrap_or_default();
            let track = |n: usize| project.tracks[n % project.tracks.len()].id;
            // Effect ตัวที่ n ของคลิปนั้น และชื่อค่าตัวที่ k (รวมความแรง)
            let fx = |c: usize, n: usize, k: usize| {
                let clip = project.find_clip(pick(c))?;
                let effect = clip.effects.get(n % clip.effects.len().max(1))?;
                let mut keys = vec![INTENSITY.to_owned()];
                keys.extend(effect.kind.spec().params.iter().map(|p| p.key.to_owned()));
                Some((clip.id, effect.id, keys[k % keys.len()].clone()))
            };
            // ลำดับหลัง track สุดท้ายคือ Master
            let bus = |n: usize| project.tracks.get(n % (project.tracks.len() + 1)).map(|t| t.id);
            let filter = |t: usize, n: usize| {
                let filters = match bus(t) {
                    Some(id) => &project.find_track(id)?.filters,
                    None => &project.master.filters,
                };
                filters.get(n % filters.len().max(1)).cloned()
            };
            let command = match step {
                Step::Volume(c, value, frame) => T::SetVolume { clips: vec![pick(c)], value, frame },
                Step::VolumeKey(c, frame) => T::ToggleVolumeKeyframe { clips: vec![pick(c)], frame },
                Step::Mix(t, gain, input, pan) => T::SetMix { track: bus(t), gain_db: Some(gain), input_db: Some(input), pan: Some(pan) },
                Step::AddFilter(t, k) => T::AddFilter { track: bus(t), kind: FilterKind::ALL[k] },
                Step::FilterParam(t, n, k, value) => {
                    let Some(f) = filter(t, n) else { continue };
                    let params = f.kind.spec().params;
                    let key = params[k % params.len()].key.to_owned();
                    T::SetFilterParams { track: bus(t), filter: f.id, values: vec![(key, value)], reset: k % 7 == 0 }
                }
                Step::MoveFilter(t, n, to) => {
                    let Some(f) = filter(t, n) else { continue };
                    T::MoveFilter { track: bus(t), filter: f.id, to }
                }
                Step::RemoveFilter(t, n) => {
                    let Some(f) = filter(t, n) else { continue };
                    T::RemoveFilter { track: bus(t), filter: f.id }
                }
                Step::Chain(t, p, replace) => {
                    T::ApplyFilters { track: bus(t), filters: ve_core::audio::chain_presets()[p].filters.clone(), replace }
                }
                Step::AddText(at) => T::AddText { text: Box::default(), x: 0.0, y: 1e9, at },
                Step::SetText(c, enter, duration) => {
                    use ve_core::text::{TextMotion, TextPatch};
                    let motion = Some(TextMotion::Pop);
                    let patch = if enter {
                        TextPatch { enter: motion, enter_duration: Some(duration), ..TextPatch::default() }
                    } else {
                        TextPatch { exit: motion, exit_duration: Some(duration), ..TextPatch::default() }
                    };
                    T::SetText { clips: vec![pick(c)], patch: Box::new(patch) }
                }
                Step::Sounds(c, bits) => T::SetSounds { clip: pick(c), sounds: (0..3).filter(|s| bits & (1 << s) != 0).collect() },
                Step::Unlink(a, b) => T::Unlink { clips: vec![pick(a), pick(b)] },
                Step::Link(a, b) => T::Link { clips: vec![pick(a), pick(b)] },
                Step::Undo => { h.undo(); continue }
                Step::Redo => { h.redo(); continue }
                Step::Place(m, at) => T::Place { media: vec![project.media[m].id], at, track: None, mode: None },
                Step::Move(c, to) => T::Move { clip: pick(c), to, track: None },
                Step::Trim(c, start, to) => {
                    let edge = if start { Edge::Start } else { Edge::End };
                    T::Trim { clip: pick(c), edge, to }
                }
                Step::Split(at, c) => T::Split { at, clips: c.map(pick).into_iter().collect() },
                Step::Delete(c) => T::Delete { clips: vec![pick(c)] },
                Step::CloseGaps => T::CloseGaps,
                Step::AddTrack(visual) => T::AddTrack { kind: if visual { V } else { A } },
                Step::RemoveTrack(t) => T::RemoveTrack { track: track(t) },
                Step::Lock(t, locked) => T::SetTrack {
                    track: track(t), locked: Some(locked), hidden: None, muted: None, solo: None, gain_db: None,
                },
                Step::MoveTo(c, to, t) => T::Move { clip: pick(c), to, track: Some(track(t)) },
                Step::RippleDelete(c) => T::RippleDelete { clips: vec![pick(c)] },
                Step::Speed(c, speed) => T::SetSpeed { clips: vec![pick(c)], speed },
                Step::Param(c, k, value, frame) => T::SetParam { clips: vec![pick(c)], param: ParamKind::ALL[k], value, frame },
                Step::Key(c, k, frame) => T::ToggleKeyframe { clips: vec![pick(c)], param: ParamKind::ALL[k], frame },
                Step::AddEffect(c, k) => T::AddEffect { clips: vec![pick(c)], kind: EffectKind::ALL[k] },
                Step::EffectParam(c, e, k, value, frame) => {
                    let Some((clip, effect, key)) = fx(c, e, k) else { continue };
                    T::SetEffectParam { clip, effect, key, value, frame }
                }
                Step::EffectKey(c, e, k, frame) => {
                    let Some((clip, effect, key)) = fx(c, e, k) else { continue };
                    T::ToggleEffectKeyframe { clip, effect, key, frame }
                }
                Step::MoveEffect(c, e, to) => {
                    let Some((clip, effect, _)) = fx(c, e, 0) else { continue };
                    T::MoveEffect { clip, effect, to }
                }
                Step::Curve(c, k, points) => {
                    let curve = ve_core::color::CURVES[k].to_owned();
                    T::SetEffectCurve { clip: pick(c), effect: uuid::Uuid::nil(), curve, points }
                }
                Step::CopyGrade(from, to) => {
                    let Some(clip) = project.find_clip(pick(from)) else { continue };
                    let effects = clip.effects.iter().filter(|e| e.kind == EffectKind::Grade).cloned().collect();
                    T::ApplyGrade { clips: vec![pick(to)], effects }
                }
                Step::RemoveEffect(c, e) => {
                    let Some((clip, effect, _)) = fx(c, e, 0) else { continue };
                    T::RemoveEffect { clip, effect }
                }
                Step::Transition(c, start, k, duration) => {
                    let edge = if start { Edge::Start } else { Edge::End };
                    T::SetTransition { clips: vec![pick(c)], edge, kind: TransitionKind::ALL[k], duration }
                }
                Step::TransitionLength(c, start, duration) => {
                    let edge = if start { Edge::Start } else { Edge::End };
                    T::SetTransitionDuration { clip: pick(c), edge, duration }
                }
                Step::RemoveTransition(c, start) => {
                    let edge = if start { Edge::Start } else { Edge::End };
                    T::RemoveTransition { clip: pick(c), edge }
                }
                Step::RippleTrim(c, start, to) => {
                    let edge = if start { Edge::Start } else { Edge::End };
                    T::RippleTrim { clip: pick(c), edge, to }
                }
                Step::MoveMany(a, b, by) => T::MoveClips { clips: vec![pick(a), pick(b)], by },
                Step::PlaceMode(m, at, insert) => {
                    use ve_core::edit::PlaceMode::{Insert, Overwrite};
                    let mode = Some(if insert { Insert } else { Overwrite });
                    T::Place { media: vec![project.media[m].id], at: Some(at), track: None, mode }
                }
                Step::Copy(c, at, insert) => {
                    let id = pick(c);
                    let link = project.find_clip(id).and_then(|c| c.link);
                    let items = project
                        .tracks
                        .iter()
                        .flat_map(|t| t.clips.iter().map(move |c| (t.id, c)))
                        .filter(|(_, c)| c.id == id || (link.is_some() && c.link == link))
                        .map(|(track, c)| ve_core::edit::PasteItem {
                            track, media: c.media_id, sound: c.sound, text: c.text.clone(), offset: 0, duration: c.duration, source_in: c.source_in, speed: c.speed, link: c.link,
                            transform: c.transform.clone(), effects: c.effects.clone(), transitions: c.transitions.clone(), volume: c.volume.clone(),
                        })
                        .collect();
                    T::Paste { items, at, insert }
                }
            };
            let changes_tracks = matches!(command, T::SetTrack { .. } | T::RemoveTrack { .. });
            let is_edit_of_clip = matches!(
                command,
                T::Move { .. } | T::Trim { .. } | T::Split { .. } | T::RippleTrim { .. } | T::MoveClips { .. } | T::SetSpeed { .. }
            );
            let total = |p: &Project| p.tracks.iter().flat_map(|t| &t.clips).count();
            if run(&mut h, command).is_ok() {
                let after = h.current();
                prop_assert_eq!(after.check_timeline(), Ok(()));
                check_transitions(&after);
                if is_edit_of_clip {
                    prop_assert!(total(&after) >= total(&project), "a clip disappeared");
                }
                // track ที่ล็อกต้องเหมือนเดิมทุกประการ ยกเว้นคำสั่งที่ปลดล็อกหรือลบ track
                let content = |t: &ve_core::timeline::Track| {
                    t.clips.iter().map(|c| (c.id, c.start, c.duration, c.source_in, c.speed)).collect::<Vec<_>>()
                };
                for locked in project.tracks.iter().filter(|t| t.locked && !changes_tracks) {
                    let now = after.find_track(locked.id).map(content);
                    prop_assert_eq!(now, Some(content(locked)), "a locked track changed");
                }
            }
        }
        while h.can_undo() { h.undo(); }
        prop_assert_eq!(h.current(), original);
    }
}

fn track_id(h: &History, kind: TrackKind, nth: usize) -> Uuid {
    let project = h.current();
    let mut tracks = project.tracks.iter().filter(|t| t.kind == kind);
    tracks.nth(nth).unwrap().id
}

fn set(track: Uuid) -> T {
    T::SetTrack {
        track,
        locked: None,
        hidden: None,
        muted: None,
        solo: None,
        gain_db: None,
    }
}

fn lock(h: &mut History, track: Uuid, locked: bool) {
    let T::SetTrack {
        track,
        hidden,
        muted,
        solo,
        gain_db,
        ..
    } = set(track)
    else {
        unreachable!()
    };
    let command = T::SetTrack {
        track,
        locked: Some(locked),
        hidden,
        muted,
        solo,
        gain_db,
    };
    run(h, command).unwrap();
}

fn on(h: &History, track: Uuid) -> Vec<(i64, i64)> {
    let project = h.current();
    let track = project.find_track(track).unwrap();
    track.clips.iter().map(|c| (c.start, c.duration)).collect()
}

#[test]
fn tracks_can_be_added_renamed_and_removed() {
    let mut h = history(FPS30);
    run(&mut h, T::AddTrack { kind: V }).unwrap();
    run(&mut h, T::AddTrack { kind: A }).unwrap();
    let project = h.current();
    let names: Vec<&str> = project.tracks.iter().map(|t| t.name.as_str()).collect();
    // track ภาพที่อยู่หลังแสดงทับ จึงเป็นตัวบนสุด
    assert_eq!(names, ["ภาพ 1", "ภาพ 2", "เสียง 1", "เสียง 2"]);

    let top = track_id(&h, V, 1);
    let rename = |name: &str| T::RenameTrack {
        track: top,
        name: name.into(),
    };
    run(&mut h, rename("  ข้อความ ")).unwrap();
    assert_eq!(h.current().find_track(top).unwrap().name, "ข้อความ");
    assert_eq!(run(&mut h, rename("   ")), Err(EditError::BadName));
    assert_eq!(
        run(&mut h, rename(&"ก".repeat(41))),
        Err(EditError::BadName)
    );

    // วางไฟล์ภาพและเสียงลง track บน แล้วลบ track นั้น เสียงยังอยู่แต่ไม่ลิงก์
    let media = vec![h.current().media[AV].id];
    run(
        &mut h,
        T::Place {
            media,
            at: None,
            track: Some(top),
            mode: None,
        },
    )
    .unwrap();
    assert_eq!(on(&h, top), [(0, 100)]);
    let before = h.current();
    run(&mut h, T::RemoveTrack { track: top }).unwrap();
    assert_eq!(clips(&h, V).len(), 0);
    assert_eq!(clips(&h, A)[0].link, None);
    h.undo();
    assert_eq!(h.current(), before);

    let first = track_id(&h, A, 0);
    run(&mut h, T::RemoveTrack { track: first }).unwrap();
    let last = track_id(&h, A, 0);
    assert_eq!(
        run(&mut h, T::RemoveTrack { track: last }),
        Err(EditError::LastTrack)
    );
}

#[test]
fn hidden_muted_and_solo_tracks() {
    let mut h = history(FPS30);
    place(&mut h, STILL, Some(0));
    run(&mut h, T::AddTrack { kind: V }).unwrap();
    let top = track_id(&h, V, 1);
    let media = vec![h.current().media[3].id];
    run(
        &mut h,
        T::Place {
            media,
            at: Some(0),
            track: Some(top),
            mode: None,
        },
    )
    .unwrap();
    let shown = |h: &History| h.current().visual_at(10).0.map(|c| c.media_id);
    assert_eq!(shown(&h), Some(h.current().media[3].id));
    let T::SetTrack {
        track,
        locked,
        muted,
        solo,
        gain_db,
        ..
    } = set(top)
    else {
        unreachable!()
    };
    run(
        &mut h,
        T::SetTrack {
            track,
            locked,
            hidden: Some(true),
            muted,
            solo,
            gain_db,
        },
    )
    .unwrap();
    assert_eq!(shown(&h), Some(h.current().media[STILL].id));

    run(&mut h, T::AddTrack { kind: A }).unwrap();
    run(&mut h, T::AddTrack { kind: A }).unwrap();
    let audible = |h: &History| {
        h.current()
            .audible()
            .map(|t| t.name.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(audible(&h), ["เสียง 1", "เสียง 2", "เสียง 3"]);
    let (second, third) = (track_id(&h, A, 1), track_id(&h, A, 2));
    let T::SetTrack {
        track,
        locked,
        hidden,
        solo,
        gain_db,
        ..
    } = set(second)
    else {
        unreachable!()
    };
    run(
        &mut h,
        T::SetTrack {
            track,
            locked,
            hidden,
            muted: Some(true),
            solo,
            gain_db,
        },
    )
    .unwrap();
    assert_eq!(audible(&h), ["เสียง 1", "เสียง 3"]);
    let T::SetTrack {
        track,
        locked,
        hidden,
        muted,
        gain_db,
        ..
    } = set(third)
    else {
        unreachable!()
    };
    run(
        &mut h,
        T::SetTrack {
            track,
            locked,
            hidden,
            muted,
            solo: Some(true),
            gain_db,
        },
    )
    .unwrap();
    assert_eq!(audible(&h), ["เสียง 3"]);

    let T::SetTrack {
        track,
        locked,
        hidden,
        muted,
        solo,
        ..
    } = set(third)
    else {
        unreachable!()
    };
    run(
        &mut h,
        T::SetTrack {
            track,
            locked,
            hidden,
            muted,
            solo,
            gain_db: Some(40.0),
        },
    )
    .unwrap();
    let gain = h.current().find_track(third).unwrap().gain_db;
    assert!((gain - 12.0).abs() < f32::EPSILON);
}

#[test]
fn locked_tracks_stay_where_they_are() {
    let mut h = history(FPS30);
    let bottom = track_id(&h, V, 0);
    place(&mut h, STILL, Some(0));
    place(&mut h, STILL, Some(300));
    run(&mut h, T::AddTrack { kind: V }).unwrap();
    let top = track_id(&h, V, 1);
    let media = vec![h.current().media[STILL].id];
    run(
        &mut h,
        T::Place {
            media,
            at: Some(200),
            track: Some(top),
            mode: None,
        },
    )
    .unwrap();
    lock(&mut h, top, true);

    // คลิปบน track ที่ล็อกแก้ไม่ได้ ย้ายเข้าไปก็ไม่ได้
    let pinned = h.current().find_track(top).unwrap().clips[0].id;
    assert_eq!(
        run(
            &mut h,
            T::Delete {
                clips: vec![pinned]
            }
        ),
        Err(EditError::Locked(top))
    );
    let free = clips(&h, V)[0].id;
    let into_locked = T::Move {
        clip: free,
        to: 900,
        track: Some(top),
    };
    assert_eq!(run(&mut h, into_locked), Err(EditError::Locked(top)));
    let wrong = T::Move {
        clip: free,
        to: 900,
        track: Some(track_id(&h, A, 0)),
    };
    assert_eq!(run(&mut h, wrong), Err(EditError::WrongTrack));

    // ปิดช่องว่างได้ แต่คลิปที่ล็อกอยู่ที่เดิม
    run(&mut h, T::CloseGaps).unwrap();
    // ช่วงที่ว่างทุก track คือ 150 ถึง 200 เท่านั้น
    assert_eq!(on(&h, bottom), [(0, 150), (250, 150)]);
    assert_eq!(on(&h, top), [(200, 150)]);

    // ภาพกับเสียงที่ลิงก์กัน ถ้าเสียงถูกล็อกภาพก็ไม่ถูกเลื่อน
    let mut h = history(FPS30);
    place(&mut h, AV, Some(0));
    place(&mut h, AV, Some(200));
    let sound = track_id(&h, A, 0);
    lock(&mut h, sound, true);
    assert_eq!(run(&mut h, T::CloseGaps), Err(EditError::NoChange));
    let audio_only = vec![h.current().media[SOUND].id];
    let place_sound = T::Place {
        media: audio_only,
        at: None,
        track: None,
        mode: None,
    };
    assert_eq!(
        run(&mut h, place_sound.clone()),
        Err(EditError::Locked(track_id(&h, A, 0)))
    );
    run(&mut h, T::AddTrack { kind: A }).unwrap();
    run(&mut h, place_sound).unwrap();
    assert_eq!(on(&h, track_id(&h, A, 1)), [(300, 70)]);
}

#[test]
fn clips_move_between_tracks_of_the_same_kind() {
    let mut h = history(FPS30);
    place(&mut h, AV, Some(0));
    run(&mut h, T::AddTrack { kind: V }).unwrap();
    let top = track_id(&h, V, 1);
    let video = clips(&h, V)[0].clone();
    run(
        &mut h,
        T::Move {
            clip: video.id,
            to: 30,
            track: Some(top),
        },
    )
    .unwrap();
    assert_eq!(on(&h, top), [(30, 100)]);
    assert_eq!(on(&h, track_id(&h, V, 0)), []);
    // เสียงที่ลิงก์อยู่ track เดิมแต่เลื่อนตาม
    assert_eq!(on(&h, track_id(&h, A, 0)), [(30, 100)]);
    assert_eq!(h.current().check_timeline(), Ok(()));
}

fn place_at(h: &mut History, which: usize, at: i64, mode: Option<ve_core::edit::PlaceMode>) {
    let media = vec![h.current().media[which].id];
    run(
        h,
        T::Place {
            media,
            at: Some(at),
            track: None,
            mode,
        },
    )
    .unwrap();
}

fn ids(h: &History, kind: TrackKind) -> Vec<Uuid> {
    clips(h, kind).iter().map(|c| c.id).collect()
}

#[test]
fn ripple_delete_closes_only_what_is_empty_on_every_track() {
    let mut h = history(FPS30);
    place(&mut h, AV, Some(0));
    place(&mut h, AV, Some(100));
    run(&mut h, T::AddTrack { kind: V }).unwrap();
    let top = track_id(&h, V, 1);
    let media = vec![h.current().media[STILL].id];
    run(
        &mut h,
        T::Place {
            media,
            at: Some(50),
            track: Some(top),
            mode: None,
        },
    )
    .unwrap();

    let first = ids(&h, V)[0];
    run(&mut h, T::RippleDelete { clips: vec![first] }).unwrap();
    // 50 ถึง 100 ยังมีภาพนิ่งใน track บน จึงปิดได้แค่ 50 เฟรม
    assert_eq!(ranges(&h, V), [(50, 150, 0)]);
    assert_eq!(ranges(&h, A), [(50, 150, 0)]);
    assert_eq!(on(&h, top), [(0, 150)]);
    assert_eq!(h.current().check_timeline(), Ok(()));
}

#[test]
fn ripple_trim_keeps_picture_and_sound_together() {
    let mut h = history(FPS30);
    place(&mut h, AV, Some(0));
    place(&mut h, AV, Some(100));
    let first = ids(&h, V)[0];
    run(
        &mut h,
        T::RippleTrim {
            clip: first,
            edge: Edge::End,
            to: 60,
        },
    )
    .unwrap();
    assert_eq!(ranges(&h, V), [(0, 60, 0), (60, 160, 0)]);
    assert_eq!(ranges(&h, A), [(0, 60, 0), (60, 160, 0)]);

    let second = ids(&h, V)[1];
    run(
        &mut h,
        T::RippleTrim {
            clip: second,
            edge: Edge::Start,
            to: 90,
        },
    )
    .unwrap();
    assert_eq!(ranges(&h, V), [(0, 60, 0), (60, 130, 30)]);
    assert_eq!(ranges(&h, A), [(0, 60, 0), (60, 130, 30)]);

    // ยืดกลับ ดันคลิปหลังออก และยืดได้ไม่เกินความยาวไฟล์
    run(
        &mut h,
        T::RippleTrim {
            clip: first,
            edge: Edge::End,
            to: 500,
        },
    )
    .unwrap();
    assert_eq!(ranges(&h, V), [(0, 100, 0), (100, 170, 30)]);
    run(
        &mut h,
        T::RippleTrim {
            clip: second,
            edge: Edge::Start,
            to: 50,
        },
    )
    .unwrap();
    assert_eq!(ranges(&h, A), [(0, 100, 0), (100, 200, 0)]);
    assert_eq!(h.current().check_timeline(), Ok(()));
}

#[test]
fn insert_pushes_every_track_and_overwrite_replaces_only_its_own() {
    use ve_core::edit::PlaceMode::{Insert, Overwrite};
    let mut h = history(FPS30);
    place(&mut h, AV, Some(0));
    place_at(&mut h, STILL, 40, Some(Insert));
    assert_eq!(ranges(&h, V), [(0, 40, 0), (40, 190, 0), (190, 250, 40)]);
    assert_eq!(ranges(&h, A), [(0, 40, 0), (190, 250, 40)]);
    assert_eq!(h.current().check_timeline(), Ok(()));

    let mut h = history(FPS30);
    place(&mut h, AV, Some(0));
    place_at(&mut h, STILL, 20, Some(Overwrite));
    assert_eq!(ranges(&h, V), [(0, 20, 0), (20, 170, 0)]);
    // เสียงไม่ถูกทับ จึงอยู่ครบแต่ไม่ลิงก์กับภาพที่เหลือแล้ว
    assert_eq!(ranges(&h, A), [(0, 100, 0)]);
    assert_eq!(clips(&h, A)[0].link, None);
    assert_eq!(clips(&h, V)[0].link, None);

    // ทับด้วยไฟล์ที่มีภาพและเสียง ส่วนที่เหลือของทั้งสอง track ยังลิงก์กัน
    let mut h = history(FPS30);
    place(&mut h, AV, Some(0));
    place_at(&mut h, AV, 30, Some(Overwrite));
    assert_eq!(ranges(&h, V), [(0, 30, 0), (30, 130, 0)]);
    let (video, audio) = (clips(&h, V), clips(&h, A));
    assert!(video[0].link.is_some() && video[0].link == audio[0].link);
    assert!(video[1].link.is_some() && video[1].link == audio[1].link);
    assert_ne!(video[0].link, video[1].link);
}

#[test]
fn paste_copies_with_new_links_and_move_clips_keeps_spacing() {
    use ve_core::edit::PasteItem;
    let mut h = history(FPS30);
    place(&mut h, AV, Some(0));
    let project = h.current();
    let items: Vec<PasteItem> = project
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(move |c| (t.id, c)))
        .map(|(track, c)| PasteItem {
            track,
            media: c.media_id,
            sound: c.sound,
            text: None,
            offset: c.start,
            duration: 50,
            source_in: c.source_in,
            speed: c.speed,
            link: c.link,
            transform: c.transform.clone(),
            effects: c.effects.clone(),
            transitions: c.transitions.clone(),
            volume: c.volume.clone(),
        })
        .collect();
    run(
        &mut h,
        T::Paste {
            items: items.clone(),
            at: 300,
            insert: false,
        },
    )
    .unwrap();
    let (video, audio) = (clips(&h, V), clips(&h, A));
    assert_eq!(ranges(&h, V), [(0, 100, 0), (300, 350, 0)]);
    assert!(video[1].link.is_some() && video[1].link == audio[1].link);
    assert_ne!(video[1].link, video[0].link);
    run(
        &mut h,
        T::Paste {
            items,
            at: 0,
            insert: true,
        },
    )
    .unwrap();
    assert_eq!(ranges(&h, A), [(0, 50, 0), (50, 150, 0), (350, 400, 0)]);

    let mut h = history(FPS30);
    place(&mut h, STILL, Some(0));
    place(&mut h, STILL, Some(200));
    place(&mut h, STILL, Some(400));
    let [a, b, _] = ids(&h, V)[..] else {
        unreachable!()
    };
    run(
        &mut h,
        T::MoveClips {
            clips: vec![a, b],
            by: 30,
        },
    )
    .unwrap();
    assert_eq!(
        on(&h, track_id(&h, V, 0)),
        [(30, 150), (230, 150), (400, 150)]
    );
    assert_eq!(
        run(
            &mut h,
            T::MoveClips {
                clips: vec![a, b],
                by: 100
            }
        ),
        Err(EditError::Occupied)
    );
    // เลื่อนไปก่อนเวลา 0 ไม่ได้ ชุดคลิปหยุดที่ 0 โดยระยะห่างเท่าเดิม
    run(
        &mut h,
        T::MoveClips {
            clips: vec![a, b],
            by: -500,
        },
    )
    .unwrap();
    assert_eq!(
        on(&h, track_id(&h, V, 0)),
        [(0, 150), (200, 150), (400, 150)]
    );
}

#[test]
fn speed_changes_length_ripples_and_keeps_sound_with_picture() {
    let mut h = history(FPS30);
    place(&mut h, AV, None);
    place(&mut h, SOUND, None);
    let fast = clips(&h, V)[0].id;
    // เร็วขึ้นสองเท่าใช้เนื้อหาเดิม 100 เฟรมใน 50 เฟรม ส่วนหลังเลื่อนเข้ามา
    run(
        &mut h,
        T::SetSpeed {
            clips: vec![fast],
            speed: 200,
        },
    )
    .unwrap();
    assert_eq!(ranges(&h, V), [(0, 50, 0)]);
    assert_eq!(ranges(&h, A), [(0, 50, 0), (50, 120, 0)]);
    assert!(clips(&h, V)[0].speed == 200 && clips(&h, A)[0].speed == 200);
    // ตัดแบ่งที่เฟรม 20 ส่วนหลังเริ่มที่เฟรม 40 ของไฟล์
    run(
        &mut h,
        T::Split {
            at: 20,
            clips: vec![],
        },
    )
    .unwrap();
    assert_eq!(ranges(&h, V), [(0, 20, 0), (20, 50, 40)]);
    assert_eq!(ranges(&h, A)[..2], [(0, 20, 0), (20, 50, 40)]);
    // ช้าลงครึ่งหนึ่งยืดเป็น 60 เฟรม ดันเสียงที่อยู่หลังออกไป
    let rest = clips(&h, V)[1].id;
    run(
        &mut h,
        T::SetSpeed {
            clips: vec![rest],
            speed: 50,
        },
    )
    .unwrap();
    assert_eq!(ranges(&h, V), [(0, 20, 0), (20, 140, 40)]);
    assert_eq!(ranges(&h, A), [(0, 20, 0), (20, 140, 40), (140, 210, 0)]);
    // ยืดขอบท้ายไม่ได้เกินไฟล์ที่ความเร็วนี้: เหลือ 60 เฟรมของไฟล์คือ 120 เฟรม
    let longer = T::Trim {
        clip: rest,
        edge: Edge::End,
        to: 500,
    };
    assert_eq!(run(&mut h, longer), Err(EditError::NoChange));
    assert_eq!(h.current().check_timeline(), Ok(()));
    for _ in 0..3 {
        h.undo();
    }
    assert_eq!(ranges(&h, V), [(0, 100, 0)]);
    assert_eq!(clips(&h, V)[0].speed, 100);
}

#[test]
fn speed_is_refused_for_pictures_and_out_of_range() {
    let mut h = history(FPS30);
    place(&mut h, STILL, None);
    place(&mut h, AV, None);
    let still = clips(&h, V)[0].id;
    let video = clips(&h, V)[1].id;
    assert_eq!(
        run(
            &mut h,
            T::SetSpeed {
                clips: vec![still],
                speed: 200
            }
        ),
        Err(EditError::BadSpeed)
    );
    assert_eq!(
        run(
            &mut h,
            T::SetSpeed {
                clips: vec![video],
                speed: 5
            }
        ),
        Err(EditError::BadSpeed)
    );
    assert_eq!(
        run(
            &mut h,
            T::SetSpeed {
                clips: vec![video],
                speed: 100
            }
        ),
        Err(EditError::NoChange)
    );
    // ภาพนิ่งที่เลือกมาพร้อมกันถูกข้าม
    run(
        &mut h,
        T::SetSpeed {
            clips: vec![still, video],
            speed: 400,
        },
    )
    .unwrap();
    assert_eq!(ranges(&h, V), [(0, 150, 0), (150, 175, 0)]);
}

#[test]
fn clips_saved_before_speed_existed_play_at_normal_speed() {
    let json = r#"{"id":"00000000-0000-0000-0000-000000000001","mediaId":"00000000-0000-0000-0000-000000000002","start":3,"duration":4,"sourceIn":0,"link":null}"#;
    let clip: Clip = serde_json::from_str(json).unwrap();
    assert_eq!(clip.speed, 100);
}

/// ค่าภาพของคลิปที่เห็น ณ ตำแหน่งบน Timeline
fn shown(h: &History, kind: ParamKind, frame: i64) -> Option<f64> {
    let p = h.current();
    let clip = p
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Visual)
        .find_map(|t| t.clip_at(frame))?;
    Some(clip.transform.param(kind).at(frame - clip.start))
}

fn animate_opacity(h: &mut History, clip: Uuid) {
    // 100 ที่เฟรม 10 ลดเหลือ 0 ที่เฟรม 50 แบบค่อยๆ เริ่มและค่อยๆ หยุด
    run(
        h,
        T::ToggleKeyframe {
            clips: vec![clip],
            param: ParamKind::Opacity,
            frame: 10,
        },
    )
    .unwrap();
    run(
        h,
        T::ToggleKeyframe {
            clips: vec![clip],
            param: ParamKind::Opacity,
            frame: 50,
        },
    )
    .unwrap();
    run(
        h,
        T::SetParam {
            clips: vec![clip],
            param: ParamKind::Opacity,
            value: 0.0,
            frame: 50,
        },
    )
    .unwrap();
    let ease = Interpolation::EaseInOut;
    run(
        h,
        T::SetInterpolation {
            clips: vec![clip],
            param: ParamKind::Opacity,
            frame: 10,
            interpolation: ease,
        },
    )
    .unwrap();
}

#[test]
fn params_change_only_pictures_and_are_limited() {
    let mut h = history(FPS30);
    place(&mut h, AV, None);
    let visual = clips(&h, V)[0].id;
    let sound = clips(&h, A)[0].id;
    // คลิปเสียงที่ลิงก์อยู่ถูกข้าม
    run(
        &mut h,
        T::SetParam {
            clips: vec![visual, sound],
            param: ParamKind::Scale,
            value: 5000.0,
            frame: 0,
        },
    )
    .unwrap();
    assert_eq!(clips(&h, V)[0].transform.scale.value, 1000.0);
    assert!(clips(&h, A)[0].transform.is_default());
    assert_eq!(
        run(
            &mut h,
            T::SetParam {
                clips: vec![sound],
                param: ParamKind::X,
                value: 1.0,
                frame: 0
            }
        ),
        Err(EditError::WrongTrack)
    );
    assert_eq!(
        run(
            &mut h,
            T::SetParam {
                clips: vec![visual],
                param: ParamKind::Scale,
                value: 1000.0,
                frame: 0
            }
        ),
        Err(EditError::NoChange)
    );
    run(
        &mut h,
        T::SetParam {
            clips: vec![visual],
            param: ParamKind::Opacity,
            value: f64::NAN,
            frame: 0,
        },
    )
    .unwrap_err();
    // ค่าที่ปรับแล้วเก็บในไฟล์ ค่าเริ่มต้นไม่เก็บ
    let json = serde_json::to_string(&clips(&h, V)[0]).unwrap();
    assert!(json.contains(r#""scale":{"value":1000.0}"#), "{json}");
    assert!(
        !serde_json::to_string(&clips(&h, A)[0])
            .unwrap()
            .contains("transform")
    );
    run(
        &mut h,
        T::ResetParams {
            clips: vec![visual],
            param: None,
        },
    )
    .unwrap();
    assert!(clips(&h, V)[0].transform.is_default());
    h.undo();
    assert_eq!(clips(&h, V)[0].transform.scale.value, 1000.0);
}

#[test]
fn keyframes_animate_and_survive_split_and_trim() {
    let mut h = history(FPS30);
    place(&mut h, AV, None);
    let visual = clips(&h, V)[0].id;
    animate_opacity(&mut h, visual);
    let before: Vec<f64> = (0..100)
        .map(|f| shown(&h, ParamKind::Opacity, f).unwrap())
        .collect();
    assert_eq!(before[0], 100.0);
    assert!((before[30] - 50.0).abs() < 1e-9);
    assert!(before[20] > 75.0, "eases in");
    assert_eq!(before[60], 0.0);

    // ตัดแบ่งกลางการเปลี่ยน และตัดหัวคลิปทิ้ง ภาพที่เหลือต้องเหมือนเดิมทุกเฟรม
    run(
        &mut h,
        T::Split {
            at: 25,
            clips: vec![],
        },
    )
    .unwrap();
    run(
        &mut h,
        T::Trim {
            clip: visual,
            edge: Edge::Start,
            to: 5,
        },
    )
    .unwrap();
    for frame in 5..100 {
        assert_eq!(
            shown(&h, ParamKind::Opacity, frame),
            Some(before[frame as usize]),
            "{frame}"
        );
    }
    let right = clips(&h, V)[1].clone();
    assert_eq!(right.start, 25);
    assert_eq!(right.transform.opacity.keyframes[0].frame, -15);

    // ลบ Keyframe จนหมด ค่าคงที่เท่ากับค่าตรงนั้น
    run(
        &mut h,
        T::ToggleKeyframe {
            clips: vec![right.id],
            param: ParamKind::Opacity,
            frame: 10,
        },
    )
    .unwrap();
    run(
        &mut h,
        T::ToggleKeyframe {
            clips: vec![right.id],
            param: ParamKind::Opacity,
            frame: 50,
        },
    )
    .unwrap();
    assert_eq!(clips(&h, V)[1].transform.opacity.keyframes.len(), 0);
    assert_eq!(clips(&h, V)[1].transform.opacity.value, 0.0);
}

#[test]
fn copies_keep_their_look_and_frame_rate_changes_keep_keyframe_times() {
    let mut h = history(FPS30);
    place(&mut h, AV, None);
    let visual = clips(&h, V)[0].clone();
    run(
        &mut h,
        T::SetParam {
            clips: vec![visual.id],
            param: ParamKind::Rotation,
            value: 45.0,
            frame: 0,
        },
    )
    .unwrap();
    let visual = clips(&h, V)[0].clone();
    let item = |track| ve_core::edit::PasteItem {
        volume: ve_core::timeline::full_volume(),
        track,
        media: visual.media_id,
        text: None,
        offset: 0,
        duration: 10,
        source_in: visual.source_in,
        sound: 0,
        speed: 100,
        link: None,
        transform: visual.transform.clone(),
        effects: visual.effects.clone(),
        transitions: Default::default(),
    };
    let track = h.current().tracks.iter().find(|t| t.kind == V).unwrap().id;
    run(
        &mut h,
        T::Paste {
            items: vec![item(track)],
            at: 200,
            insert: false,
        },
    )
    .unwrap();
    assert_eq!(
        clips(&h, V)[1].transform.param(ParamKind::Rotation).value,
        45.0
    );
    // วางลง track เสียงไม่ได้ค่าภาพไปด้วย
    let audio_track = h.current().tracks.iter().find(|t| t.kind == A).unwrap().id;
    run(
        &mut h,
        T::Paste {
            items: vec![item(audio_track)],
            at: 300,
            insert: false,
        },
    )
    .unwrap();
    assert!(clips(&h, A).iter().all(|c| c.transform.is_default()));

    run(
        &mut h,
        T::ResetParams {
            clips: vec![visual.id],
            param: Some(ParamKind::Rotation),
        },
    )
    .unwrap();
    animate_opacity(&mut h, visual.id);
    let mut settings = h.current().settings.clone();
    settings.frame_rate = FrameRate { num: 60, den: 1 };
    h.apply(Command::ChangeSettings(settings)).unwrap();
    let keys: Vec<i64> = clips(&h, V)[0]
        .transform
        .opacity
        .keyframes
        .iter()
        .map(|k| k.frame)
        .collect();
    assert_eq!(keys, vec![20, 100]);
    assert!(clips(&h, A)[0].transform.is_default());
    assert_eq!(h.current().check_timeline(), Ok(()));
}

#[test]
fn clips_saved_before_transforms_existed_look_the_same() {
    let json = r#"{"id":"00000000-0000-0000-0000-000000000001","mediaId":"00000000-0000-0000-0000-000000000002","start":3,"duration":4,"sourceIn":0,"link":null}"#;
    let clip: Clip = serde_json::from_str(json).unwrap();
    assert_eq!(clip.transform, Transform::default());
}

#[test]
fn several_values_change_in_one_step() {
    let mut h = history(FPS30);
    place(&mut h, AV, None);
    let visual = clips(&h, V)[0].id;
    run(
        &mut h,
        T::ToggleKeyframe {
            clips: vec![visual],
            param: ParamKind::Y,
            frame: 0,
        },
    )
    .unwrap();
    run(
        &mut h,
        T::SetParams {
            clips: vec![visual],
            values: vec![(ParamKind::X, 50.0), (ParamKind::Y, -20.0)],
            frame: 30,
        },
    )
    .unwrap();
    let t = clips(&h, V)[0].transform.clone();
    assert_eq!(t.x.value, 50.0);
    // y มี Keyframe อยู่แล้ว จึงได้ Keyframe ใหม่ที่เฟรม 30
    assert_eq!(
        t.y.keyframes
            .iter()
            .map(|k| (k.frame, k.value))
            .collect::<Vec<_>>(),
        vec![(0, 0.0), (30, -20.0)]
    );
    h.undo();
    assert_eq!(clips(&h, V)[0].transform.x.value, 0.0);
}

fn effects(h: &History) -> Vec<Effect> {
    clips(h, V)[0].effects.clone()
}

#[test]
fn effects_are_added_reordered_switched_and_removed() {
    let mut h = history(FPS30);
    place(&mut h, AV, None);
    let visual = clips(&h, V)[0].id;
    let sound = clips(&h, A)[0].id;
    // คลิปเสียงที่เลือกรวมมาถูกข้าม
    for kind in [EffectKind::Blur, EffectKind::Sharpen, EffectKind::Glow] {
        run(
            &mut h,
            T::AddEffect {
                clips: vec![visual, sound],
                kind,
            },
        )
        .unwrap();
    }
    assert!(clips(&h, A)[0].effects.is_empty());
    let order = |h: &History| effects(h).iter().map(|e| e.kind).collect::<Vec<_>>();
    assert_eq!(
        order(&h),
        [EffectKind::Blur, EffectKind::Sharpen, EffectKind::Glow]
    );
    assert_eq!(
        run(
            &mut h,
            T::AddEffect {
                clips: vec![sound],
                kind: EffectKind::Blur
            }
        ),
        Err(EditError::WrongTrack)
    );

    let sharpen = effects(&h)[1].id;
    run(
        &mut h,
        T::MoveEffect {
            clip: visual,
            effect: sharpen,
            to: 0,
        },
    )
    .unwrap();
    assert_eq!(
        order(&h),
        [EffectKind::Sharpen, EffectKind::Blur, EffectKind::Glow]
    );
    run(
        &mut h,
        T::MoveEffect {
            clip: visual,
            effect: sharpen,
            to: 99,
        },
    )
    .unwrap();
    assert_eq!(
        order(&h),
        [EffectKind::Blur, EffectKind::Glow, EffectKind::Sharpen]
    );
    assert_eq!(
        run(
            &mut h,
            T::MoveEffect {
                clip: visual,
                effect: sharpen,
                to: 2
            }
        ),
        Err(EditError::NoChange)
    );

    run(
        &mut h,
        T::SetEffectEnabled {
            clip: visual,
            effect: sharpen,
            enabled: false,
        },
    )
    .unwrap();
    assert_eq!(effects(&h)[2].intensity(0), 0.0);
    run(
        &mut h,
        T::RemoveEffect {
            clip: visual,
            effect: sharpen,
        },
    )
    .unwrap();
    assert_eq!(order(&h), [EffectKind::Blur, EffectKind::Glow]);
    assert_eq!(
        run(
            &mut h,
            T::RemoveEffect {
                clip: visual,
                effect: sharpen
            }
        ),
        Err(EditError::UnknownEffect(sharpen))
    );
    // ทุกขั้นย้อนได้ (เพิ่ม 3 ย้าย 2 ปิด 1 ลบ 1)
    for _ in 0..7 {
        h.undo();
    }
    assert!(effects(&h).is_empty());
}

#[test]
fn effect_values_are_limited_animate_and_reset() {
    let mut h = history(FPS30);
    place(&mut h, AV, None);
    let visual = clips(&h, V)[0].id;
    run(
        &mut h,
        T::AddEffect {
            clips: vec![visual],
            kind: EffectKind::Blur,
        },
    )
    .unwrap();
    let blur = effects(&h)[0].id;
    let set = |h: &mut History, key: &str, value: f64, frame: i64| {
        run(
            h,
            T::SetEffectParam {
                clip: visual,
                effect: blur,
                key: key.into(),
                value,
                frame,
            },
        )
    };
    set(&mut h, "radius", 5000.0, 0).unwrap();
    assert_eq!(effects(&h)[0].value("radius", 0), 200.0);
    assert_eq!(
        set(&mut h, "nothing", 1.0, 0),
        Err(EditError::UnknownParam("nothing".into()))
    );
    // ตัวเลือกปัดเป็นตัวเลือกที่ใกล้ที่สุดและไม่มี Keyframe
    set(&mut h, "direction", 1.4, 0).unwrap();
    assert_eq!(effects(&h)[0].choice("direction"), 1);
    assert_eq!(
        run(
            &mut h,
            T::ToggleEffectKeyframe {
                clip: visual,
                effect: blur,
                key: "direction".into(),
                frame: 0
            }
        ),
        Err(EditError::NoChange)
    );

    // ความแรงจาก 0 ที่เฟรม 0 ไป 100 ที่เฟรม 40
    for frame in [0, 40] {
        run(
            &mut h,
            T::ToggleEffectKeyframe {
                clip: visual,
                effect: blur,
                key: INTENSITY.into(),
                frame,
            },
        )
        .unwrap();
    }
    set(&mut h, INTENSITY, 0.0, 0).unwrap();
    let e = &effects(&h)[0];
    assert_eq!(e.intensity(0), 0.0);
    assert!((e.intensity(20) - 0.5).abs() < 1e-9);
    assert_eq!(e.intensity(40), 1.0);
    run(
        &mut h,
        T::SetEffectInterpolation {
            clip: visual,
            effect: blur,
            key: INTENSITY.into(),
            frame: 0,
            interpolation: Interpolation::EaseIn,
        },
    )
    .unwrap();
    assert!(effects(&h)[0].intensity(20) < 0.5, "eases in");

    // ตัดแบ่งแล้วทั้งสองส่วนยังเปลี่ยนค่าเหมือนเดิมทุกเฟรม
    let before: Vec<f64> = (0..60).map(|f| effects(&h)[0].intensity(f)).collect();
    run(
        &mut h,
        T::Split {
            at: 25,
            clips: vec![],
        },
    )
    .unwrap();
    let right = clips(&h, V)[1].clone();
    for frame in 25..60 {
        assert_eq!(
            right.effects[0].intensity(frame - 25),
            before[frame as usize],
            "{frame}"
        );
    }
    assert_eq!(
        right.effects[0].id,
        effects(&h)[0].id,
        "ids only have to differ within a clip"
    );

    run(
        &mut h,
        T::ResetEffect {
            clip: visual,
            effect: blur,
            key: Some(INTENSITY.into()),
        },
    )
    .unwrap();
    assert_eq!(effects(&h)[0].intensity(0), 1.0);
    run(
        &mut h,
        T::ResetEffect {
            clip: visual,
            effect: blur,
            key: None,
        },
    )
    .unwrap();
    assert_eq!(
        effects(&h)[0],
        Effect {
            id: blur,
            ..Effect::new(EffectKind::Blur)
        }
    );
    assert_eq!(h.current().check_timeline(), Ok(()));
}

#[test]
fn a_set_of_effects_is_applied_with_fresh_ids() {
    let mut h = history(FPS30);
    place(&mut h, AV, None);
    place(&mut h, AV, None);
    let both: Vec<Uuid> = clips(&h, V).iter().map(|c| c.id).collect();
    run(
        &mut h,
        T::AddEffect {
            clips: vec![both[0]],
            kind: EffectKind::Noise,
        },
    )
    .unwrap();
    let preset = vec![
        Effect::new(EffectKind::Vignette),
        Effect::new(EffectKind::Grain),
    ];
    run(
        &mut h,
        T::ApplyEffects {
            clips: both.clone(),
            effects: preset.clone(),
            replace: false,
            motion: None,
            placement: Placement::Start,
            keep_place: false,
        },
    )
    .unwrap();
    let first = &clips(&h, V)[0].effects;
    assert_eq!(
        first.iter().map(|e| e.kind).collect::<Vec<_>>(),
        [EffectKind::Noise, EffectKind::Vignette, EffectKind::Grain]
    );
    assert!(first.iter().all(|e| !preset.iter().any(|p| p.id == e.id)));
    run(
        &mut h,
        T::ApplyEffects {
            clips: both,
            effects: preset,
            replace: true,
            motion: None,
            placement: Placement::Start,
            keep_place: false,
        },
    )
    .unwrap();
    assert!(clips(&h, V).iter().all(|c| c.effects.len() == 2));
    // ค่าที่ผิดช่วงไม่ถูกใส่
    let mut broken = Effect::new(EffectKind::Blur);
    broken.params.get_mut("radius").unwrap().value = -3.0;
    let id = clips(&h, V)[0].id;
    assert!(
        run(
            &mut h,
            T::ApplyEffects {
                clips: vec![id],
                effects: vec![broken],
                replace: false,
                motion: None,
                placement: Placement::Start,
                keep_place: false,
            }
        )
        .is_err()
    );
    assert_eq!(h.current().check_timeline(), Ok(()));
}

#[test]
fn files_without_effects_still_open_and_bad_effects_are_refused() {
    let json = r#"{"id":"00000000-0000-0000-0000-000000000001","mediaId":"00000000-0000-0000-0000-000000000002","start":3,"duration":4,"sourceIn":0,"link":null}"#;
    let clip: Clip = serde_json::from_str(json).unwrap();
    assert!(clip.effects.is_empty());
    assert!(!serde_json::to_string(&clip).unwrap().contains("effects"));

    let mut h = history(FPS30);
    place(&mut h, AV, None);
    let mut project = (*h.current()).clone();
    let blur = Effect::new(EffectKind::Blur);
    project.tracks[1].clips[0].effects = vec![blur.clone()];
    assert!(
        project.check_timeline().is_err(),
        "sound clips have no effects"
    );
    project.tracks[1].clips[0].effects.clear();
    project.tracks[0].clips[0].effects = vec![blur.clone(), blur];
    assert!(project.check_timeline().is_err(), "ids repeat");
}

/// ช่วงของ Transition ไม่ทับกัน และทุกเฟรมในช่วงใช้คลิปที่ถูกต้อง
fn check_transitions(project: &Project) {
    for track in project.tracks.iter().filter(|t| t.kind == V) {
        let mut last = 0;
        for a in track.transitions() {
            assert!(
                a.start >= last && a.end > a.start,
                "{} {} {last}",
                a.start,
                a.end
            );
            last = a.end;
            for frame in a.start..a.end {
                assert_eq!(track.transition_at(frame), Some(a));
                assert!((0.0..=1.0).contains(&a.progress(frame)));
                assert!(track.clip_at(frame).is_some_and(
                    |c| Some(c.id) == a.from.map(|c| c.id) || Some(c.id) == a.to.map(|c| c.id)
                ));
            }
        }
    }
}

fn set_tr(h: &mut History, clip: Uuid, edge: Edge, kind: TransitionKind, d: Option<i64>) {
    run(
        h,
        T::SetTransition {
            clips: vec![clip],
            edge,
            kind,
            duration: d,
        },
    )
    .unwrap();
}

fn spans(h: &History) -> Vec<(i64, i64, bool)> {
    // เฉพาะของภาพ เสียงที่ลิงก์กันมีตำแหน่งเดียวกัน
    let picture: Vec<Uuid> = clips(h, V).iter().map(|c| c.id).collect();
    let views = h.current().transition_views();
    views
        .iter()
        .filter(|v| picture.contains(&v.clip))
        .map(|v| (v.start, v.end, v.previous.is_some()))
        .collect()
}

#[test]
fn a_transition_sits_on_the_cut_and_shrinks_with_its_clips() {
    let mut h = history(FPS30);
    place(&mut h, AV, None);
    place(&mut h, AV, None);
    let track = |h: &History| {
        h.current()
            .tracks
            .iter()
            .find(|t| t.kind == V)
            .unwrap()
            .clone()
    };
    let ids: Vec<Uuid> = track(&h).clips.iter().map(|c| c.id).collect();
    // จากขอบท้ายของคลิปแรก ไปอยู่ที่จุดตัดเดียวกับต้นคลิปที่สอง
    set_tr(
        &mut h,
        ids[0],
        Edge::End,
        TransitionKind::CrossDissolve,
        None,
    );
    assert_eq!(spans(&h), [(85, 115, true)]);
    // ใช้เนื้อหาเต็มไฟล์ทั้งสองคลิป จึงต้องค้างภาพทั้งสองฝั่ง
    let view = &h.current().transition_views()[0];
    assert_eq!((view.held_before, view.held_after), (15, 15));
    assert_eq!(track(&h).clips_shown(100).len(), 2);
    assert_eq!(track(&h).clips_shown(115).len(), 1);
    // ตัดท้ายคลิปแรกออก แล้วคลิปหลังเลื่อนตาม เนื้อหาที่ตัดออกใช้แทนการค้าง
    run(
        &mut h,
        T::RippleTrim {
            clip: ids[0],
            edge: Edge::End,
            to: 60,
        },
    )
    .unwrap();
    assert_eq!(spans(&h), [(45, 75, true)]);
    assert_eq!(h.current().transition_views()[0].held_after, 0);
    // คลิปสั้นกว่าความยาวที่ตั้งไว้
    run(
        &mut h,
        T::RippleTrim {
            clip: ids[0],
            edge: Edge::End,
            to: 8,
        },
    )
    .unwrap();
    assert_eq!(spans(&h), [(0, 23, true)]);
    set_tr(&mut h, ids[0], Edge::Start, TransitionKind::FadeIn, None);
    assert_eq!(spans(&h), [(0, 4, false), (4, 23, true)]);
    // ย้ายออกไปไม่ติดกันแล้ว เหลือครึ่งเดียวจากความว่าง
    run(
        &mut h,
        T::MoveClips {
            clips: vec![ids[1]],
            by: 50,
        },
    )
    .unwrap();
    assert_eq!(spans(&h), [(0, 8, false), (58, 88, false)]);
    check_transitions(&h.current());
    for _ in 0..6 {
        assert!(h.undo());
    }
    assert_eq!(spans(&h), []);
}

#[test]
fn fades_and_joined_transitions_replace_each_other_at_one_cut() {
    let mut h = history(FPS30);
    place(&mut h, AV, None);
    place(&mut h, STILL, None);
    let ids: Vec<Uuid> = h.current().tracks[0].clips.iter().map(|c| c.id).collect();
    set_tr(&mut h, ids[0], Edge::End, TransitionKind::FadeOut, Some(20));
    set_tr(
        &mut h,
        ids[1],
        Edge::Start,
        TransitionKind::FadeIn,
        Some(10),
    );
    assert_eq!(spans(&h), [(80, 100, false), (100, 110, false)]);
    set_tr(&mut h, ids[1], Edge::Start, TransitionKind::Wipe, None);
    assert_eq!(spans(&h), [(95, 105, true)]);
    set_tr(&mut h, ids[0], Edge::End, TransitionKind::FadeOut, Some(20));
    assert_eq!(spans(&h), [(80, 100, false)]);
    // Fade เริ่มจากว่างสนิท และจบที่ว่างสนิท
    let project = h.current();
    let active = project.tracks[0].transition_at(99).unwrap();
    assert_eq!(active.progress(99), 1.0);
    // Fade In ไปที่ต้นคลิปเสมอไม่ว่าเลือกขอบใด
    set_tr(&mut h, ids[1], Edge::End, TransitionKind::FadeIn, None);
    assert!(h.current().tracks[0].clips[1].transitions.start.is_some());
}

#[test]
fn transition_values_split_and_files() {
    let mut h = history(FPS30);
    place(&mut h, AV, None);
    let clip = h.current().tracks[0].clips[0].id;
    set_tr(&mut h, clip, Edge::Start, TransitionKind::Wipe, None);
    set_tr(&mut h, clip, Edge::End, TransitionKind::Blur, None);
    let param = |key: &str, value| T::SetTransitionParam {
        clip,
        edge: Edge::Start,
        key: key.into(),
        value,
    };
    run(&mut h, param("softness", 900.0)).unwrap();
    run(&mut h, param("direction", 1.7)).unwrap();
    assert_eq!(
        run(&mut h, param("nope", 1.0)),
        Err(EditError::UnknownParam("nope".into()))
    );
    let start = h.current().tracks[0].clips[0]
        .transitions
        .start
        .clone()
        .unwrap();
    assert_eq!(
        (start.value("softness"), start.choice("direction")),
        (100.0, 2)
    );
    // ตัดแบ่ง: แต่ละขอบอยู่กับชิ้นของตัวเอง ทั้งภาพและเสียงที่ได้ Fade ตามภาพ
    run(
        &mut h,
        T::Split {
            at: 50,
            clips: vec![],
        },
    )
    .unwrap();
    let project = h.current();
    let clips = &project.tracks[0].clips;
    assert!(clips[0].transitions.start.is_some() && clips[0].transitions.end.is_none());
    assert!(clips[1].transitions.start.is_none() && clips[1].transitions.end.is_some());
    let sound = &project.tracks[1].clips;
    assert!(sound[0].transitions.start.is_some() && sound[0].transitions.end.is_none());
    assert!(sound[1].transitions.start.is_none() && sound[1].transitions.end.is_some());
    assert!(sound.iter().all(|c| c.transitions.for_audio()));
    let text = serde_json::to_string(&*project).unwrap();
    let back: Project = serde_json::from_str(&text).unwrap();
    assert_eq!(&back, &*project);
    // Fade Out ที่ต้นคลิปหรือค่านอกช่วงเปิดไม่ได้
    let bad: Project = serde_json::from_str(&text.replacen("\"wipe\"", "\"fadeOut\"", 1)).unwrap();
    assert!(bad.check_timeline().is_err());
    let missing = T::RemoveTransition {
        clip,
        edge: Edge::End,
    };
    assert_eq!(
        run(&mut h, missing),
        Err(EditError::UnknownTransition(clip))
    );
    run(
        &mut h,
        T::ResetTransition {
            clip,
            edge: Edge::Start,
        },
    )
    .unwrap();
    // เปลี่ยนอัตราเฟรม ความยาวเป็นวินาทีเท่าเดิม
    let mut settings = h.current().settings.clone();
    settings.frame_rate = FrameRate { num: 60, den: 1 };
    h.apply(Command::ChangeSettings(settings)).unwrap();
    assert_eq!(
        h.current().tracks[0].clips[0]
            .transitions
            .start
            .as_ref()
            .unwrap()
            .duration,
        60
    );
}

/// หน้า Color แก้ "Color ตัวแรกของคลิป" ด้วย id ว่าง ครั้งแรกจึงสร้างให้ในขั้นเดียวของ Undo
#[test]
fn colour_is_created_on_first_use_and_replaced_in_place() {
    let mut h = history(FPS30);
    place(&mut h, AV, None);
    let clip = clips(&h, V)[0].id;
    let first = uuid::Uuid::nil();
    let kinds = |h: &History| effects(h).iter().map(|e| e.kind).collect::<Vec<_>>();
    run(
        &mut h,
        T::AddEffect {
            clips: vec![clip],
            kind: EffectKind::Blur,
        },
    )
    .unwrap();
    let set = |key: &str, value| T::SetEffectParam {
        clip,
        effect: first,
        key: key.into(),
        value,
        frame: 0,
    };
    run(&mut h, set("exposure", 9.0)).unwrap();
    assert_eq!(kinds(&h), [EffectKind::Grade, EffectKind::Blur]);
    assert_eq!(effects(&h)[0].value("exposure", 0), 5.0, "limited");
    run(&mut h, set("gainX", 30.0)).unwrap();
    assert_eq!(effects(&h).len(), 2, "the same one again");
    h.undo();
    h.undo();
    assert_eq!(kinds(&h), [EffectKind::Blur], "one step creates and sets");
    h.redo();
    h.redo();

    let curve = |curve: &str, points: Vec<[f64; 2]>| T::SetEffectCurve {
        clip,
        effect: first,
        curve: curve.into(),
        points,
    };
    let bend = vec![[0.0, 0.0], [0.5, 0.7], [1.0, 1.0]];
    run(&mut h, curve("master", bend.clone())).unwrap();
    assert_eq!(effects(&h)[0].curves["master"], bend);
    let before = h.current();
    for bad in [
        curve("master", vec![[0.5, 0.0], [0.2, 1.0]]),
        curve("nope", bend.clone()),
        T::SetEffectCurve {
            clip,
            effect: effects(&h)[1].id,
            curve: "red".into(),
            points: bend.clone(),
        },
    ] {
        assert!(h.apply(Command::Timeline(bad)).is_err());
    }
    assert_eq!(h.current(), before);
    run(&mut h, curve("master", vec![])).unwrap();
    assert!(effects(&h)[0].curves.is_empty());
    run(&mut h, curve("hueHue", vec![[0.4, 0.9]])).unwrap();

    // ใส่ชุดสีใหม่แทนที่เดิมใน chain
    let grade = effects(&h)[0].id;
    run(
        &mut h,
        T::MoveEffect {
            clip,
            effect: grade,
            to: 1,
        },
    )
    .unwrap();
    run(
        &mut h,
        T::AddEffect {
            clips: vec![clip],
            kind: EffectKind::Glow,
        },
    )
    .unwrap();
    let mut look = Effect::new(EffectKind::Grade);
    look.param_mut("contrast").unwrap().0.value = 40.0;
    run(
        &mut h,
        T::ApplyGrade {
            clips: vec![clip],
            effects: vec![look.clone()],
        },
    )
    .unwrap();
    assert_eq!(
        kinds(&h),
        [EffectKind::Blur, EffectKind::Grade, EffectKind::Glow]
    );
    let now = &effects(&h)[1];
    assert_eq!(
        (now.value("contrast", 0), now.value("exposure", 0)),
        (40.0, 0.0)
    );
    assert!(now.curves.is_empty() && now.id != look.id);
    let blur = Effect::new(EffectKind::Blur);
    let wrong = T::ApplyGrade {
        clips: vec![clip],
        effects: vec![blur],
    };
    assert_eq!(h.apply(Command::Timeline(wrong)), Err(EditError::NoChange));

    run(&mut h, curve("red", bend)).unwrap();
    run(
        &mut h,
        T::ResetEffect {
            clip,
            effect: first,
            key: None,
        },
    )
    .unwrap();
    let now = &effects(&h)[1];
    assert!(now.curves.is_empty() && now.value("contrast", 0) == 0.0);
}

fn transition_of(h: &History, clip: Uuid, edge: Edge) -> Option<(TransitionKind, i64)> {
    let project = h.current();
    let t = project.find_clip(clip).unwrap().transitions.at(edge)?;
    Some((t.kind, t.duration))
}

#[test]
fn linked_sound_follows_the_transition_of_its_picture() {
    let mut h = history(FPS30);
    place(&mut h, AV, None);
    place(&mut h, AV, None);
    let ids = |h: &History, kind| clips(h, kind).iter().map(|c| c.id).collect::<Vec<_>>();
    let (video, audio) = (ids(&h, V), ids(&h, A));
    let cross = TransitionKind::CrossDissolve;
    // Wipe ใส่ที่ท้ายคลิปแรก เก็บที่ต้นคลิปหลัง เสียงได้ Crossfade ที่จุดเดียวกัน
    set_tr(&mut h, video[0], Edge::End, TransitionKind::Wipe, Some(24));
    assert_eq!(
        transition_of(&h, video[1], Edge::Start),
        Some((TransitionKind::Wipe, 24))
    );
    assert_eq!(transition_of(&h, audio[1], Edge::Start), Some((cross, 24)));
    let length = |clip, duration| T::SetTransitionDuration {
        clip,
        edge: Edge::Start,
        duration,
    };
    run(&mut h, length(video[1], 40)).unwrap();
    assert_eq!(transition_of(&h, audio[1], Edge::Start), Some((cross, 40)));
    // แก้ที่เสียงไม่กระทบภาพ
    run(&mut h, length(audio[1], 10)).unwrap();
    assert_eq!(
        transition_of(&h, video[1], Edge::Start),
        Some((TransitionKind::Wipe, 40))
    );
    assert_eq!(transition_of(&h, audio[1], Edge::Start), Some((cross, 10)));
    run(
        &mut h,
        T::RemoveTransition {
            clip: video[1],
            edge: Edge::Start,
        },
    )
    .unwrap();
    assert_eq!(transition_of(&h, audio[1], Edge::Start), None);
    // เสียงอย่างเดียวได้แบบของเสียง และเลือกทั้งภาพและเสียงใส่ครั้งเดียวไม่ซ้ำ
    set_tr(&mut h, audio[0], Edge::Start, TransitionKind::Blur, Some(5));
    assert_eq!(transition_of(&h, audio[0], Edge::Start), Some((cross, 5)));
    assert_eq!(transition_of(&h, video[0], Edge::Start), None);
    let both = vec![video[1], audio[1]];
    run(
        &mut h,
        T::SetTransition {
            clips: both,
            edge: Edge::End,
            kind: TransitionKind::FadeOut,
            duration: Some(8),
        },
    )
    .unwrap();
    assert_eq!(
        transition_of(&h, video[1], Edge::End),
        transition_of(&h, audio[1], Edge::End)
    );
    // track เสียงที่ล็อกไม่เปลี่ยน แต่ภาพยังใส่ได้
    let sound = track_id(&h, A, 0);
    lock(&mut h, sound, true);
    set_tr(
        &mut h,
        video[0],
        Edge::Start,
        TransitionKind::FadeIn,
        Some(12),
    );
    assert_eq!(transition_of(&h, audio[0], Edge::Start), Some((cross, 5)));
}

#[test]
fn clip_volume_belongs_to_sound_and_keeps_its_keyframes_when_cut() {
    let mut h = history(FPS30);
    place(&mut h, AV, Some(10));
    let (video, audio) = (clips(&h, V)[0].id, clips(&h, A)[0].id);
    let set = |clip, value, frame| T::SetVolume {
        clips: vec![clip],
        value,
        frame,
    };
    assert_eq!(
        run(&mut h, set(video, -6.0, 10)),
        Err(EditError::WrongTrack)
    );
    run(
        &mut h,
        T::ToggleVolumeKeyframe {
            clips: vec![video, audio],
            frame: 10,
        },
    )
    .unwrap();
    run(&mut h, set(audio, -200.0, 50)).unwrap();
    let volume = |h: &History, n: usize, frame| {
        let clip = &clips(h, A)[n];
        clip.volume.at(frame - clip.start)
    };
    assert_eq!(
        (volume(&h, 0, 10), volume(&h, 0, 30), volume(&h, 0, 50)),
        (0.0, -30.0, -60.0)
    );
    run(
        &mut h,
        T::Split {
            at: 30,
            clips: vec![],
        },
    )
    .unwrap();
    assert_eq!((volume(&h, 0, 20), volume(&h, 1, 40)), (-15.0, -45.0));
    let second = clips(&h, A)[1].id;
    run(
        &mut h,
        T::ResetVolume {
            clips: vec![second],
        },
    )
    .unwrap();
    assert_eq!(volume(&h, 1, 40), 0.0);
}

#[test]
fn filters_live_on_sound_tracks_and_the_master() {
    let mut h = history(FPS30);
    let (picture, sound) = (track_id(&h, V, 0), track_id(&h, A, 0));
    let add = |track, kind| T::AddFilter { track, kind };
    assert_eq!(
        run(&mut h, add(Some(picture), FilterKind::Gain)),
        Err(EditError::WrongTrack)
    );
    run(&mut h, add(Some(sound), FilterKind::Gain)).unwrap();
    run(&mut h, add(Some(sound), FilterKind::Reverb)).unwrap();
    run(&mut h, add(None, FilterKind::Limiter)).unwrap();
    let filters = |h: &History| h.current().find_track(sound).unwrap().filters.clone();
    let (gain, reverb) = (filters(&h)[0].id, filters(&h)[1].id);
    run(
        &mut h,
        T::MoveFilter {
            track: Some(sound),
            filter: reverb,
            to: 0,
        },
    )
    .unwrap();
    assert_eq!(
        filters(&h).iter().map(|f| f.id).collect::<Vec<_>>(),
        [reverb, gain]
    );
    let values = |values: &[(&str, f64)], reset| T::SetFilterParams {
        track: Some(sound),
        filter: reverb,
        reset,
        values: values.iter().map(|(k, v)| ((*k).to_owned(), *v)).collect(),
    };
    run(&mut h, values(&[("mix", 900.0), ("size", 10.0)], false)).unwrap();
    assert_eq!(
        (filters(&h)[0].value("mix"), filters(&h)[0].value("size")),
        (100.0, 10.0)
    );
    // ค่าสำเร็จรูปคืนค่าอื่นเป็นค่าเริ่มต้น
    run(&mut h, values(&[("mix", 40.0)], true)).unwrap();
    assert_eq!(
        (filters(&h)[0].value("mix"), filters(&h)[0].value("size")),
        (40.0, 50.0)
    );
    assert_eq!(
        run(&mut h, values(&[("nope", 1.0)], false)),
        Err(EditError::UnknownParam("nope".into()))
    );
    let chain: Vec<Filter> = ve_core::audio::chain_presets()[0].filters.clone();
    let apply = |replace| T::ApplyFilters {
        track: Some(sound),
        filters: chain.clone(),
        replace,
    };
    run(&mut h, apply(true)).unwrap();
    assert_eq!(filters(&h).len(), chain.len());
    for _ in 0..4 {
        run(&mut h, apply(false)).unwrap();
    }
    assert_eq!(run(&mut h, apply(false)), Err(EditError::TooManyFilters));
    lock(&mut h, sound, true);
    assert_eq!(
        run(&mut h, add(Some(sound), FilterKind::Gain)),
        Err(EditError::Locked(sound))
    );

    // ไฟล์จากรุ่นก่อนไม่มีค่าเหล่านี้ และต้องเปิดได้โดยเสียงไม่เปลี่ยน
    let mut old = serde_json::to_value(&*h.current()).unwrap();
    old.as_object_mut().unwrap().remove("master");
    for track in old["tracks"].as_array_mut().unwrap() {
        for key in ["filters", "pan", "inputDb"] {
            track.as_object_mut().unwrap().remove(key);
        }
    }
    let project: Project = serde_json::from_value(old).unwrap();
    assert_eq!(project.check_timeline(), Ok(()));
    assert!(project.master.filters.is_empty() && project.tracks[1].filters.is_empty());
}
