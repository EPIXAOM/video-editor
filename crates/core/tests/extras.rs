//! Marker คำบรรยาย และการวางเสียงพากย์
#![allow(clippy::unwrap_used)]

use uuid::Uuid;
use ve_core::audio::{Filter, FilterKind};
use ve_core::marker::{MarkerColor, MarkerPatch};
use ve_core::media::{AudioInfo, FrameRate, MediaInfo, MediaKind, MediaRef};
use ve_core::subtitle::{Cue, cues_of, decode, default_style, parse, to_cues, to_srt};
use ve_core::text::Text;
use ve_core::timeline::TrackKind;
use ve_core::transform::ParamKind;
use ve_core::{Command, EditError, History, Project, Settings, Ticks, TimelineCommand as T};

const FPS30: FrameRate = FrameRate { num: 30, den: 1 };

fn history() -> History {
    let settings = Settings {
        width: 1920,
        height: 1080,
        frame_rate: FPS30,
        sample_rate: 48_000,
    };
    History::opened(Project::new("t".into(), settings).unwrap())
}

fn run(h: &mut History, command: T) -> Result<(), EditError> {
    h.apply(Command::Timeline(command))
}

fn cue(start: i64, duration: i64, content: &str) -> Cue {
    Cue {
        start,
        duration,
        content: content.into(),
    }
}

fn subtitles(track: Option<Uuid>, cues: Vec<Cue>) -> T {
    let (text, x, y) = default_style(1920, 1080);
    T::AddSubtitles {
        track,
        text: Box::new(text),
        x,
        y,
        cues,
    }
}

fn mark(h: &mut History, start: i64, length: i64) {
    let marker = MarkerPatch {
        start: Some(start),
        length: Some(length),
        ..MarkerPatch::default()
    };
    run(h, T::AddMarker { marker }).unwrap();
}

fn spans(h: &History) -> Vec<(i64, i64)> {
    let project = h.current();
    project
        .markers
        .iter()
        .map(|m| (m.start, m.length))
        .collect()
}

#[test]
fn markers_are_points_or_ranges_in_time_order() {
    let mut h = history();
    mark(&mut h, 300, 60);
    mark(&mut h, 90, 0);
    assert_eq!(spans(&h), [(90, 0), (300, 60)]);
    let id = h.current().markers[0].id;
    let change = MarkerPatch {
        start: Some(400),
        length: Some(-5),
        name: Some("  ช่วงเปิดเรื่อง  ".into()),
        color: Some(MarkerColor::Red),
    };
    run(&mut h, T::SetMarker { id, marker: change }).unwrap();
    assert_eq!(spans(&h), [(300, 60), (400, 0)]);
    let project = h.current();
    let marker = &project.markers[1];
    assert_eq!((marker.id, marker.name.as_str()), (id, "ช่วงเปิดเรื่อง"));

    let text = serde_json::to_string(&*project).unwrap();
    let back: Project = serde_json::from_str(&text).unwrap();
    assert_eq!(back.markers, project.markers);

    run(&mut h, T::RemoveMarkers { ids: vec![id] }).unwrap();
    assert_eq!(spans(&h), [(300, 60)]);
    let missing = run(&mut h, T::RemoveMarkers { ids: vec![id] });
    assert_eq!(missing, Err(EditError::UnknownMarker(id)));
    h.undo();
    assert_eq!(h.current().markers.len(), 2);
}

#[test]
fn markers_stay_at_their_time_when_the_frame_rate_changes() {
    let mut h = history();
    mark(&mut h, 30, 0);
    mark(&mut h, 60, 45);
    mark(&mut h, 90, 1);
    let settings = Settings {
        frame_rate: FrameRate { num: 10, den: 1 },
        ..h.current().settings.clone()
    };
    h.apply(Command::ChangeSettings(settings)).unwrap();
    assert_eq!(spans(&h), [(10, 0), (20, 15), (30, 1)]);
}

#[test]
fn a_project_without_markers_is_written_as_before() {
    let text = serde_json::to_string(&*history().current()).unwrap();
    assert!(!text.contains("markers") && !text.contains("subtitles"));
}

#[test]
fn subtitles_get_their_own_track_and_never_overlap() {
    let mut h = history();
    let lines = vec![
        cue(60, 60, "สอง"),
        cue(0, 90, "หนึ่ง"),
        cue(60, 30, "พูดพร้อมกัน"),
        cue(200, 0, "ไม่มีเวลา"),
    ];
    run(&mut h, subtitles(None, lines)).unwrap();
    let project = h.current();
    let track = project.tracks.iter().find(|t| t.subtitles).unwrap();
    assert_eq!(track.kind, TrackKind::Visual);
    let id = track.id;
    assert_eq!(
        cues_of(track),
        [cue(0, 60, "หนึ่ง"), cue(60, 60, "สอง\nพูดพร้อมกัน")]
    );
    // เพิ่มทีละบรรทัดในช่องว่าง ยาวได้ถึงบรรทัดถัดไปเท่านั้น
    run(&mut h, subtitles(Some(id), vec![cue(300, 90, "ท้าย")])).unwrap();
    run(&mut h, subtitles(Some(id), vec![cue(250, 90, "แทรก")])).unwrap();
    let project = h.current();
    let cues = cues_of(project.find_track(id).unwrap());
    assert_eq!(cues[2], cue(250, 50, "แทรก"));
    let blocked = run(&mut h, subtitles(Some(id), vec![cue(70, 9, "ซ้อน")]));
    assert_eq!(blocked, Err(EditError::Occupied));

    // ข้อความทั่วไปไม่ลงมาอยู่ในรายการคำบรรยาย
    let title = T::AddText {
        text: Box::new(Text::default()),
        x: 0.0,
        y: 0.0,
        at: 1000,
    };
    run(&mut h, title).unwrap();
    assert_eq!(cues_of(h.current().find_track(id).unwrap()).len(), 4);
}

#[test]
fn one_line_shares_its_style_with_the_whole_track() {
    let mut h = history();
    run(
        &mut h,
        subtitles(
            None,
            vec![cue(0, 30, "ก"), cue(30, 30, "ข"), cue(60, 30, "ค")],
        ),
    )
    .unwrap();
    let ids: Vec<_> = {
        let project = h.current();
        let track = project.tracks.iter().find(|t| t.subtitles).unwrap();
        track.clips.iter().map(|c| c.id).collect()
    };
    let text = Box::new(Text {
        size: 80.0,
        ..Text::default()
    });
    let look = T::ApplyTitle {
        clips: vec![ids[1]],
        text,
        x: 0.0,
        y: -300.0,
    };
    run(&mut h, look).unwrap();
    run(&mut h, T::ShareTextStyle { clip: ids[1] }).unwrap();
    let project = h.current();
    for (id, content) in ids.iter().zip(["ก", "ข", "ค"]) {
        let clip = project.find_clip(*id).unwrap();
        let text = clip.text.as_ref().unwrap();
        assert_eq!((text.size, text.content.as_str()), (80.0, content));
        assert_eq!(clip.transform.param(ParamKind::Y).at(0), -300.0);
    }
}

#[test]
fn srt_and_vtt_files_are_read() {
    let srt = "\u{feff}1\r\n00:00:01,000 --> 00:00:02,500\r\n<i>สวัสดี</i> {\\an8}ครับ\r\nบรรทัดสอง\r\n\r\n2\r\n00:01:00,5 --> 00:01:02,000 X1:1\r\n1 < 2 <3\r\n3\r\n01:00:00,000 --> 01:00:01,000\r\n2024\r\n\r\n4\r\n00:00:09,000 --> 00:00:08,000\r\nย้อน\r\n";
    let texts = parse(srt);
    let found: Vec<_> = texts
        .iter()
        .map(|t| (t.start_ms, t.end_ms, t.content.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (1000, 2500, "สวัสดี ครับ\nบรรทัดสอง"),
            (60_500, 62_000, "1 < 2 <3"),
            (3_600_000, 3_601_000, "2024"),
        ]
    );
    let vtt =
        "WEBVTT\n\nNOTE หมายเหตุ\n\nintro\n00:01.000 --> 00:02.000 line:90%\n<v Anna>Hi &amp; bye\n";
    assert_eq!(parse(vtt)[0].content, "Hi & bye");
    assert_eq!(parse(vtt).len(), 1);
    assert!(parse("ไม่ใช่คำบรรยาย\n12:30 --> เย็น").is_empty());
}

#[test]
fn a_written_file_reads_back_the_same() {
    for rate in [
        FPS30,
        FrameRate {
            num: 24_000,
            den: 1001,
        },
        FrameRate {
            num: 60_000,
            den: 1001,
        },
    ] {
        let cues = vec![
            cue(1, 1, "สั้น"),
            cue(5000, 77, "ก\nข"),
            cue(200_000, 40, "ท้าย"),
        ];
        let text = to_srt(&cues, rate);
        assert_eq!(to_cues(&parse(&text), rate), cues, "{text}");
    }
    let blank = to_srt(&[cue(0, 30, " \n "), cue(30, 30, "ก\n\nข")], FPS30);
    assert_eq!(
        blank,
        "1\r\n00:00:01,000 --> 00:00:02,000\r\nก\r\nข\r\n\r\n"
    );
}

#[test]
fn old_thai_and_utf16_files_are_decoded() {
    assert_eq!(decode("สวัสดี".as_bytes()), "สวัสดี");
    assert_eq!(decode(&[0xca, 0xc7, 0xd1, 0xca, 0xb4, 0xd5, b'!']), "สวัสดี!");
    let wide: Vec<u8> = "\u{feff}ไทย"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    assert_eq!(decode(&wide), "ไทย");
}

fn sound(seconds: i64) -> MediaRef {
    let id = Uuid::new_v4();
    MediaRef {
        id,
        path: format!("{id}.wav").into(),
        size_bytes: 1,
        fingerprint: String::new(),
        info: MediaInfo {
            kind: MediaKind::Audio,
            duration: Some(Ticks(seconds * Ticks::PER_SECOND)),
            video: None,
            audio: Some(AudioInfo {
                codec: "pcm".into(),
                sample_rate: 48_000,
                channels: 1,
                title: None,
            }),
            container: "wav".into(),
            more_audio: None,
        },
    }
}

#[test]
fn a_voice_never_replaces_an_earlier_take() {
    let mut h = history();
    let media = sound(10);
    let id = media.id;
    h.apply(Command::AddMedia(vec![media])).unwrap();
    let filters = vec![
        Filter::new(FilterKind::HighPass),
        Filter::new(FilterKind::Limiter),
    ];
    let voice = |track, at| T::AddVoice {
        media: id,
        track,
        filters: filters.clone(),
        at,
        source_in: Ticks(Ticks::PER_SECOND / 2),
    };
    run(&mut h, voice(None, 30)).unwrap();
    let project = h.current();
    let track = project.tracks.last().unwrap();
    assert_eq!(
        (track.name.as_str(), track.filters.len()),
        ("เสียงพากย์ 1", 2)
    );
    assert_eq!((track.clips[0].start, track.clips[0].duration), (30, 285));
    let first = track.id;
    assert_ne!(track.filters[0].id, filters[0].id);

    // ช่วงว่างใช้ track เดิม ช่วงที่มีเสียงอยู่แล้วได้ track ใหม่ที่ Filter เหมือนกัน
    run(&mut h, voice(Some(first), 400)).unwrap();
    assert_eq!(h.current().find_track(first).unwrap().clips.len(), 2);
    run(&mut h, voice(Some(first), 100)).unwrap();
    let project = h.current();
    let second = project.tracks.last().unwrap();
    assert_eq!(
        (second.name.as_str(), second.filters.len()),
        ("เสียงพากย์ 2", 2)
    );
    assert_eq!(project.find_track(first).unwrap().clips.len(), 2);
}
