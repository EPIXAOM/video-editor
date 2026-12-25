//! คำบรรยาย: คลิปข้อความบน track ที่ทำเครื่องหมายว่าเป็นคำบรรยาย และไฟล์ SRT/WebVTT

use crate::media::FrameRate;
use crate::text::{MAX_CHARS, Text};
use crate::timeline::{Clip, ClipId, Frame, NORMAL_SPEED, Track, TrackId, TrackKind, full_volume};
use crate::transform::{Param, ParamKind, Transform};
use crate::transition::Transitions;
use crate::{EditError, Project, Ticks, edit};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

/// กันไฟล์ผิดชนิดที่ใหญ่มาก หนังยาวสองชั่วโมงมีราว 2,000 บรรทัด
pub const MAX_CUES: usize = 20_000;
const TRACK_NAME: &str = "คำบรรยาย";

/// คำบรรยายหนึ่งบรรทัดในหน่วยเฟรม
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Cue {
    #[ts(type = "number")]
    pub start: Frame,
    #[ts(type = "number")]
    pub duration: Frame,
    pub content: String,
}

/// คำบรรยายจากไฟล์ เวลาเป็นมิลลิวินาที
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimedText {
    pub start_ms: i64,
    pub end_ms: i64,
    pub content: String,
}

/// รูปแบบเริ่มต้น: ตัวขาวขอบดำ กลางล่างของภาพ คืนข้อความกับตำแหน่งจากกึ่งกลาง
pub fn default_style(width: u32, height: u32) -> (Text, f64, f64) {
    let (width, height) = (f64::from(width), f64::from(height));
    // ภาพแนวตั้งแคบกว่ามาก คิดจากความสูงอย่างเดียวตัวจะล้น
    let by = (height / 1080.0).min(width / 1080.0);
    let text = Text {
        content: String::new(),
        size: 52.0,
        outline_width: 4.0,
        shadow_opacity: 50.0,
        shadow_distance: 3.0,
        wrap: 84.0,
        ..Text::default()
    };
    (text.scaled(by), 0.0, (height * 0.39).round())
}

/// เรียงตามเวลา รวมบรรทัดที่เริ่มพร้อมกัน และตัดท้ายบรรทัดที่ล้ำบรรทัดถัดไป
fn arranged(mut cues: Vec<Cue>) -> Vec<Cue> {
    cues.retain(|c| c.start >= 0 && c.duration > 0);
    cues.sort_by_key(|c| c.start);
    let mut done: Vec<Cue> = Vec::with_capacity(cues.len());
    for cue in cues {
        match done.last_mut() {
            Some(last) if last.start == cue.start => {
                last.content = format!("{}\n{}", last.content, cue.content);
                last.duration = last.duration.max(cue.duration);
            }
            Some(last) => {
                last.duration = last.duration.min(cue.start - last.start);
                done.push(cue);
            }
            None => done.push(cue),
        }
    }
    done
}

/// วางบน `track` หรือ track คำบรรยายใหม่ไว้บนสุดถ้าไม่ระบุ
/// บรรทัดที่ยาวถึงคลิปถัดไปถูกตัดให้พอดี ถ้าจุดเริ่มมีคลิปอยู่แล้วจะไม่ทำ
pub(crate) fn add(
    project: &mut Project,
    track: Option<TrackId>,
    style: &Text,
    place: (f64, f64),
    cues: Vec<Cue>,
) -> Result<(), EditError> {
    if cues.len() > MAX_CUES {
        return Err(EditError::TooManyCues);
    }
    if !style.check() {
        return Err(EditError::NoChange);
    }
    let cues = arranged(cues);
    if cues.is_empty() {
        return Err(EditError::NoChange);
    }
    let index = match track {
        Some(id) => {
            let index = project.tracks.iter().position(|t| t.id == id);
            let index = index.ok_or(EditError::UnknownTrack(id))?;
            if project.tracks[index].kind != TrackKind::Visual {
                return Err(EditError::WrongTrack);
            }
            if project.tracks[index].locked {
                return Err(EditError::Locked(id));
            }
            index
        }
        None => {
            let index = edit::add_named_track(&mut project.tracks, TrackKind::Visual, TRACK_NAME);
            project.tracks[index].subtitles = true;
            index
        }
    };
    let mut transform = Transform::default();
    edit::place_at(&mut transform, place);
    let track = &mut project.tracks[index];
    let mut added = Vec::with_capacity(cues.len());
    for cue in cues {
        let after = track.clips.partition_point(|c| c.start <= cue.start);
        if track.clip_at(cue.start).is_some() {
            return Err(EditError::Occupied);
        }
        let room = track.clips.get(after).map_or(Frame::MAX, |c| c.start) - cue.start;
        let content = cue.content.chars().take(MAX_CHARS).collect();
        added.push(Clip {
            id: Uuid::new_v4(),
            media_id: Uuid::nil(),
            sound: 0,
            text: Some(Box::new(Text {
                content,
                ..style.clone()
            })),
            start: cue.start,
            duration: cue.duration.min(room),
            source_in: Ticks(0),
            speed: NORMAL_SPEED,
            link: None,
            transform: transform.clone(),
            effects: Vec::new(),
            transitions: Transitions::default(),
            volume: full_volume(),
        });
    }
    track.clips.append(&mut added);
    track.sort();
    Ok(())
}

/// ให้ข้อความทุกคลิปใน track เดียวกับ `clip` มีรูปแบบและตำแหน่งเหมือนคลิปนั้น เนื้อหาและเวลาคงเดิม
pub(crate) fn share_style(project: &mut Project, clip: ClipId) -> Result<(), EditError> {
    let source = project
        .find_clip(clip)
        .ok_or(EditError::UnknownClip(clip))?;
    let style = source.text.clone().ok_or(EditError::NotText(clip))?;
    let mut transform = source.transform.clone();
    for kind in ParamKind::ALL {
        // Keyframe ผูกกับเวลาของคลิปต้นแบบ จึงใช้ค่าที่ต้นคลิป
        let param = transform.param_mut(kind);
        *param = Param::new(param.at(0));
    }
    let track = project
        .tracks
        .iter_mut()
        .find(|t| t.clips.iter().any(|c| c.id == clip))
        .ok_or(EditError::UnknownClip(clip))?;
    if track.locked {
        return Err(EditError::Locked(track.id));
    }
    for other in track.clips.iter_mut().filter(|c| c.id != clip) {
        let Some(text) = &mut other.text else {
            continue;
        };
        let content = std::mem::take(&mut text.content);
        **text = Text {
            content,
            ..(*style).clone()
        };
        other.transform = transform.clone();
    }
    Ok(())
}

/// บรรทัดของ track ตามลำดับเวลา
pub fn cues_of(track: &Track) -> Vec<Cue> {
    let texts = track.clips.iter().filter_map(|c| {
        let text = c.text.as_ref()?;
        Some(Cue {
            start: c.start,
            duration: c.duration,
            content: text.content.clone(),
        })
    });
    texts.collect()
}

fn frame_of(ms: i64, rate: FrameRate) -> Frame {
    let up = i128::from(ms) * i128::from(rate.num);
    let down = i128::from(rate.den) * 1000;
    ((up + down / 2) / down) as Frame
}

/// แปลงเวลาจากไฟล์เป็นเฟรม บรรทัดที่สั้นกว่าหนึ่งเฟรมได้หนึ่งเฟรม
pub fn to_cues(texts: &[TimedText], rate: FrameRate) -> Vec<Cue> {
    let cue = |t: &TimedText| {
        let start = frame_of(t.start_ms, rate);
        Cue {
            start,
            duration: (frame_of(t.end_ms, rate) - start).max(1),
            content: t.content.clone(),
        }
    };
    texts.iter().map(cue).collect()
}

/// `ชั่วโมง:นาที:วินาที,มิลลิวินาที` ชั่วโมงไม่มีก็ได้ใน WebVTT
fn parse_time(text: &str) -> Option<i64> {
    let (clock, fraction) = text.split_once([',', '.']).unwrap_or((text, "0"));
    let parts: Vec<i64> = clock
        .split(':')
        .map(|p| p.trim().parse().ok().filter(|n| (0..=9999).contains(n)))
        .collect::<Option<_>>()?;
    if !(2..=3).contains(&parts.len()) {
        return None;
    }
    let seconds = parts.iter().fold(0, |all, part| all * 60 + part);
    let digits: String = fraction
        .chars()
        .take_while(char::is_ascii_digit)
        .chain("000".chars())
        .take(3)
        .collect();
    Some(seconds * 1000 + digits.parse::<i64>().ok()?)
}

/// เอารูปแบบในไฟล์ออก เช่น `<i>` และ `{\an8}` เหลือเฉพาะคำ
fn plain(line: &str) -> String {
    const TAGS: [&str; 8] = ["i", "b", "u", "s", "c", "v", "font", "lang"];
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find(['<', '{']) {
        let (before, tail) = rest.split_at(at);
        out.push_str(before);
        let close = if tail.starts_with('<') { '>' } else { '}' };
        let tag = tail.find(close).map(|end| &tail[1..end]);
        let known = tag.is_some_and(|t| {
            if close == '}' {
                return t.starts_with('\\');
            }
            let name = t.trim_start_matches('/');
            let name = name.split([' ', '.']).next().unwrap_or("");
            TAGS.iter().any(|k| k.eq_ignore_ascii_case(name)) || parse_time(name).is_some()
        });
        if known {
            rest = &tail[tag.map_or(0, str::len) + 2..];
        } else {
            // เครื่องหมายที่เป็นส่วนหนึ่งของคำพูด เช่น 1 < 2 หรือ <3
            out.push_str(&tail[..1]);
            rest = &tail[1..];
        }
    }
    out.push_str(rest);
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

/// อ่าน SRT หรือ WebVTT บรรทัดที่เวลาผิดรูปหรือไม่มีคำถูกข้าม คืนรายการว่างถ้าไม่ใช่ไฟล์คำบรรยาย
pub fn parse(text: &str) -> Vec<TimedText> {
    let time = |line: &str| {
        let (start, end) = line.split_once("-->")?;
        // WebVTT ต่อท้ายเวลาด้วยค่าการจัดวาง
        let end = end.split_whitespace().next()?;
        Some((parse_time(start.trim())?, parse_time(end)?))
    };
    let mut cues: Vec<TimedText> = Vec::new();
    // หมายเลขอยู่เหนือบรรทัดเวลา จึงตัดบล็อกด้วยบรรทัดว่าง
    let mut current: Option<(i64, i64, Vec<String>)> = None;
    let mut finish = |current: &mut Option<(i64, i64, Vec<String>)>| {
        let Some((start_ms, end_ms, lines)) = current.take() else {
            return;
        };
        let content = lines.join("\n").trim().to_owned();
        if end_ms > start_ms && !content.is_empty() && cues.len() <= MAX_CUES {
            cues.push(TimedText {
                start_ms,
                end_ms,
                content,
            });
        }
    };
    let text = text.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = text.split('\n').map(|l| l.trim_end_matches('\r')).collect();
    for (index, line) in lines.iter().enumerate() {
        if let Some((start, end)) = time(line) {
            finish(&mut current);
            current = Some((start, end, Vec::new()));
        } else if line.trim().is_empty() {
            finish(&mut current);
        } else if let Some((_, _, content)) = &mut current {
            // บางไฟล์ไม่มีบรรทัดว่างคั่น หมายเลขของบล็อกถัดไปต้องไม่กลายเป็นคำพูด
            let number = line.trim().bytes().all(|b| b.is_ascii_digit());
            if !(number && lines.get(index + 1).is_some_and(|l| time(l).is_some())) {
                content.push(plain(line));
            }
        }
    }
    finish(&mut current);
    cues
}

fn time_text(ms: i64) -> String {
    let seconds = ms / 1000;
    format!(
        "{:02}:{:02}:{:02},{:03}",
        seconds / 3600,
        seconds / 60 % 60,
        seconds % 60,
        ms % 1000
    )
}

/// เขียนเป็น SRT บรรทัดที่ไม่มีคำถูกข้าม บรรทัดว่างกลางข้อความถูกเอาออกเพราะใช้คั่นบล็อก
pub fn to_srt(cues: &[Cue], rate: FrameRate) -> String {
    let ms = |frame: Frame| {
        let up = i128::from(frame) * i128::from(rate.den) * 1000;
        let down = i128::from(rate.num);
        ((up + down / 2) / down) as i64
    };
    let mut out = String::new();
    let mut number = 0;
    for cue in cues {
        let lines = cue.content.lines().map(str::trim);
        let lines: Vec<&str> = lines.filter(|l| !l.is_empty()).collect();
        if lines.is_empty() {
            continue;
        }
        number += 1;
        let (start, end) = (ms(cue.start), ms(cue.start + cue.duration));
        out.push_str(&format!(
            "{number}\r\n{} --> {}\r\n{}\r\n\r\n",
            time_text(start),
            time_text(end),
            lines.join("\r\n")
        ));
    }
    out
}

/// UTF-8, UTF-16 หรือรหัสไทยเดิมของ Windows (874) ซึ่งไฟล์ SRT เก่าใช้
pub fn decode(bytes: &[u8]) -> String {
    let wide = |rest: &[u8], order: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = rest.as_chunks().0.iter().map(|b| order(*b)).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => return wide(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => return wide(rest, u16::from_be_bytes),
        _ => {}
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    let thai = |b: u8| match b {
        0..=0x7f => char::from(b),
        0x80 => '€',
        0x85 => '…',
        0x91 => '‘',
        0x92 => '’',
        0x93 => '“',
        0x94 => '”',
        0x95 => '•',
        0x96 => '–',
        0x97 => '—',
        0xa0 => ' ',
        0xa1..=0xda | 0xdf..=0xfb => {
            char::from_u32(0x0e00 + u32::from(b) - 0xa0).unwrap_or('\u{fffd}')
        }
        _ => '\u{fffd}',
    };
    bytes.iter().map(|b| thai(*b)).collect()
}
