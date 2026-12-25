//! คลิปบน Timeline และกฎที่ต้องเป็นจริงเสมอ

use crate::audio::{Filter, filters_ok, gain_of};
use crate::effect::Effect;
use crate::folder::folders_ok;
use crate::marker::markers_ok;
use crate::media::{FrameRate, MediaId, MediaKind, MediaRef};
use crate::text::Text;
use crate::transform::{Param, Transform};
use crate::transition::Transitions;
use crate::{EditError, Project, Ticks};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

pub type ClipId = Uuid;
/// ตำแหน่งบน Timeline นับเป็นเฟรมตามอัตราเฟรมของ Project
pub type Frame = i64;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    #[ts(type = "string")]
    pub id: ClipId,
    /// คลิปข้อความเป็น nil เพราะไม่มีไฟล์
    #[ts(type = "string")]
    pub media_id: MediaId,
    /// ลำดับแทร็กเสียงในไฟล์ที่คลิปเสียงนี้เล่น เริ่มที่ 0 คลิปภาพเป็น 0 เสมอ
    #[serde(default, skip_serializing_if = "is_first")]
    #[ts(as = "Option<u32>", optional)]
    pub sound: u32,
    /// มีเฉพาะคลิปข้อความ ซึ่งอยู่บน track ภาพและทำตัวเหมือนภาพนิ่ง
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(as = "Option<Text>", optional)]
    pub text: Option<Box<Text>>,
    #[ts(type = "number")]
    pub start: Frame,
    #[ts(type = "number")]
    pub duration: Frame,
    /// จุดเริ่มในไฟล์ต้นฉบับ ภาพนิ่งเป็น 0 เสมอ
    pub source_in: Ticks,
    /// ร้อยละของความเร็วปกติ 200 คือเร็วขึ้นสองเท่า ภาพนิ่งเป็น 100 เสมอ ไม่รองรับการเล่นถอยหลัง
    #[serde(default = "normal_speed")]
    pub speed: u32,
    /// ภาพและเสียงจากไฟล์เดียวกันมีค่านี้ตรงกัน และขยับไปด้วยกันเสมอ
    #[ts(type = "string | null")]
    pub link: Option<Uuid>,
    /// ใช้กับคลิปภาพ คลิปเสียงเป็นค่าเริ่มต้นเสมอ ไม่เก็บในไฟล์ถ้าไม่ได้ปรับ
    #[serde(default, skip_serializing_if = "Transform::is_default")]
    #[ts(as = "Option<Transform>", optional)]
    pub transform: Transform,
    /// Effect ของคลิปภาพ ทำงานตามลำดับ คลิปเสียงไม่มี
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<Effect>>", optional)]
    pub effects: Vec<Effect>,
    /// Transition ที่ขอบของคลิป คลิปเสียงมีได้เฉพาะ Crossfade, Fade In และ Fade Out
    #[serde(default, skip_serializing_if = "Transitions::is_empty")]
    #[ts(as = "Option<Transitions>", optional)]
    pub transitions: Transitions,
    /// ระดับเสียงของคลิปเสียงเป็น dB มี Keyframe ได้ คลิปภาพเป็น 0 เสมอ
    #[serde(default = "full_volume", skip_serializing_if = "is_full_volume")]
    #[ts(as = "Option<Param>", optional)]
    pub volume: Param,
}

fn is_first(sound: &u32) -> bool {
    *sound == 0
}

pub fn full_volume() -> Param {
    Param::new(0.0)
}

fn is_full_volume(volume: &Param) -> bool {
    volume.is(0.0)
}

/// ช่วงของระดับเสียงคลิป เท่ากับของ track
pub fn volume_range() -> std::ops::RangeInclusive<f64> {
    f64::from(*GAIN_RANGE.start())..=f64::from(*GAIN_RANGE.end())
}

/// ค่าภาพ Effect และ Transition ถูกต้อง และ id ของ Effect ไม่ซ้ำ
pub fn visuals_ok(transform: &Transform, effects: &[Effect], transitions: &Transitions) -> bool {
    let mut ids = std::collections::HashSet::new();
    let effects_ok = effects.iter().all(|e| e.check() && ids.insert(e.id));
    transform.check() && effects_ok && transitions.check()
}

pub const NORMAL_SPEED: u32 = 100;
pub const SPEED_RANGE: std::ops::RangeInclusive<u32> = 10..=1000;

fn normal_speed() -> u32 {
    NORMAL_SPEED
}

/// ระยะในไฟล์ต้นฉบับที่ใช้ไปเมื่อเล่นบน Timeline นาน `ticks` ที่ความเร็ว `speed`
pub fn at_speed(ticks: Ticks, speed: u32) -> Ticks {
    let scaled = i128::from(ticks.0) * i128::from(speed) / i128::from(NORMAL_SPEED);
    Ticks(i64::try_from(scaled).unwrap_or(i64::MAX))
}

/// กลับกับ [`at_speed`]: เวลาบน Timeline ที่ใช้เล่นเนื้อหา `ticks` ของไฟล์
pub fn at_normal(ticks: Ticks, speed: u32) -> Ticks {
    let scaled = i128::from(ticks.0) * i128::from(NORMAL_SPEED) / i128::from(speed.max(1));
    Ticks(i64::try_from(scaled).unwrap_or(i64::MAX))
}

impl Clip {
    /// ระยะในไฟล์ต้นฉบับของ `frames` เฟรมแรกของคลิป
    pub fn source_span(&self, frames: Frame, rate: FrameRate) -> Ticks {
        at_speed(rate.ticks(frames), self.speed)
    }

    /// เลื่อน Keyframe ทั้งค่าภาพและ Effect เมื่อต้นคลิปย้ายไป `by` เฟรมในเนื้อหา
    pub fn shift_keyframes(&mut self, by: Frame) {
        if by == 0 {
            return;
        }
        self.transform = self.transform.shifted(by);
        for effect in &mut self.effects {
            effect.params_mut().for_each(|p| p.shift(by));
        }
        self.volume.shift(by);
    }

    /// แปลงตำแหน่ง Keyframe ทั้งค่าภาพและ Effect เมื่ออัตราเฟรมเปลี่ยน
    pub fn retime_keyframes(&mut self, convert: impl Fn(Frame) -> Frame) {
        self.transform = self.transform.retimed(&convert);
        for effect in &mut self.effects {
            effect.params_mut().for_each(|p| p.retime(&convert));
        }
        self.volume.retime(&convert);
        if let Some(text) = &mut self.text {
            for duration in [&mut text.enter_duration, &mut text.exit_duration] {
                *duration = convert(*duration).max(1);
            }
        }
    }

    /// ค่าทั้งหมดถูกต้อง คลิปเสียงไม่มีค่าภาพ และคลิปภาพไม่มีระดับเสียง
    pub fn values_ok(&self, audio: bool) -> bool {
        let own = if audio {
            self.transform.is_default() && self.effects.is_empty() && self.transitions.for_audio()
        } else {
            is_full_volume(&self.volume)
        };
        own && self.volume.check(&volume_range())
            && visuals_ok(&self.transform, &self.effects, &self.transitions)
    }

    pub fn end(&self) -> Frame {
        self.start + self.duration
    }

    pub fn contains(&self, frame: Frame) -> bool {
        (self.start..self.end()).contains(&frame)
    }

    /// `next` ต่อจากคลิปนี้ทั้งบน Timeline และในไฟล์ต้นฉบับ เช่นหลังตัดแบ่งโดยไม่ได้ย้าย
    pub fn continues_into(&self, next: &Clip, rate: FrameRate) -> bool {
        self.text.is_none()
            && (self.media_id, self.sound) == (next.media_id, next.sound)
            && self.speed == next.speed
            && self.end() == next.start
            && self.source_in.0 + self.source_span(self.duration, rate).0 == next.source_in.0
    }

    pub fn overlaps(&self, start: Frame, end: Frame) -> bool {
        self.start < end && start < self.end()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum TrackKind {
    Visual,
    Audio,
}

/// คลิปเรียงตามเวลาและไม่ทับกัน
pub type TrackId = Uuid;

pub use crate::audio::GAIN_RANGE;
use crate::audio::{INPUT_RANGE, PAN_RANGE};

/// ค่าที่เพิ่มใน M5 และ M9 มีค่าเริ่มต้น ไฟล์จากเวอร์ชันก่อนจึงเปิดได้
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    #[ts(type = "string")]
    pub id: TrackId,
    pub name: String,
    pub kind: TrackKind,
    /// แก้คลิปใน track นี้ไม่ได้ และคำสั่งที่เลื่อนคลิปอื่นจะไม่เลื่อนคลิปของ track นี้
    #[serde(default)]
    pub locked: bool,
    /// ใช้กับ track ภาพ ไม่แสดงทั้งใน Preview และ Export
    #[serde(default)]
    pub hidden: bool,
    /// track ภาพที่เก็บคำบรรยาย แสดงเป็นรายการให้แก้ และส่งออกเป็น SRT ได้
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub subtitles: bool,
    /// ใช้กับ track เสียง
    #[serde(default)]
    pub muted: bool,
    /// ถ้ามี track เสียงใดเปิด Solo จะได้ยินเฉพาะ track ที่เปิด
    #[serde(default)]
    pub solo: bool,
    #[serde(default)]
    pub gain_db: f32,
    /// Gain ก่อนเข้า Filter เป็น dB
    #[serde(default)]
    pub input_db: f32,
    /// -100 คือซ้ายสุด 100 คือขวาสุด
    #[serde(default)]
    pub pan: f32,
    /// Filter ของ track เสียง ทำงานตามลำดับ
    #[serde(default)]
    pub filters: Vec<Filter>,
    pub clips: Vec<Clip>,
}

impl Track {
    pub fn new(name: &str, kind: TrackKind) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.to_owned(),
            kind,
            locked: false,
            hidden: false,
            subtitles: false,
            muted: false,
            solo: false,
            gain_db: 0.0,
            input_db: 0.0,
            pan: 0.0,
            filters: Vec::new(),
            clips: Vec::new(),
        }
    }

    /// ตัวคูณระดับเสียง
    pub fn gain(&self) -> f32 {
        gain_of(self.gain_db)
    }

    fn mix_ok(&self) -> bool {
        GAIN_RANGE.contains(&self.gain_db)
            && INPUT_RANGE.contains(&self.input_db)
            && PAN_RANGE.contains(&self.pan)
            && filters_ok(&self.filters)
            && (self.kind == TrackKind::Audio || self.filters.is_empty())
    }

    pub fn clip_at(&self, frame: Frame) -> Option<&Clip> {
        let after = self.clips.partition_point(|c| c.start <= frame);
        let clip = &self.clips[after.checked_sub(1)?];
        clip.contains(frame).then_some(clip)
    }

    pub fn is_free(&self, start: Frame, end: Frame) -> bool {
        !self.clips.iter().any(|c| c.overlaps(start, end))
    }

    pub(crate) fn sort(&mut self) {
        self.clips.sort_by_key(|c| c.start);
    }
}

/// track ที่อยู่หลังใน list แสดงทับ track ก่อนหน้า
pub fn default_tracks() -> Vec<Track> {
    vec![
        Track::new("ภาพ 1", TrackKind::Visual),
        Track::new("เสียง 1", TrackKind::Audio),
    ]
}

/// จำนวนเฟรมบน Timeline ที่ใช้ได้จาก `source_in` จนจบไฟล์ที่ความเร็ว `speed` ภาพนิ่งไม่มีขีดจำกัด
pub fn available_frames(media: &MediaRef, source_in: Ticks, speed: u32, rate: FrameRate) -> Frame {
    match media.info.duration {
        // ความยาวในไฟล์ปัดเศษมาแล้ว จึงยอมให้ขาดได้ 1/50 เฟรม
        Some(duration) if media.info.kind != MediaKind::Image => {
            let slack = rate.ticks(1).0 / 50;
            let left = at_normal(Ticks(duration.0 - source_in.0), speed);
            rate.frames(Ticks(left.0 + slack))
        }
        _ => Frame::MAX / 4,
    }
}

/// ที่มาของภาพและเสียงในคลิป
#[derive(Clone, Copy)]
pub(crate) enum Source<'a> {
    Media(&'a MediaRef),
    Text,
}

impl Source<'_> {
    /// ภาพนิ่งและข้อความไม่มีเวลาในตัวเอง จึงยืดได้ไม่จำกัดและไม่มีความเร็ว
    pub fn is_still(self) -> bool {
        match self {
            Self::Media(media) => media.info.kind == MediaKind::Image,
            Self::Text => true,
        }
    }

    pub fn available(self, source_in: Ticks, speed: u32, rate: FrameRate) -> Frame {
        match self {
            Self::Media(media) => available_frames(media, source_in, speed, rate),
            Self::Text => Frame::MAX / 4,
        }
    }

    /// `sound` คือแทร็กเสียงในไฟล์
    pub fn fits(self, track: TrackKind, sound: u32) -> bool {
        match (self, track) {
            (Self::Media(media), TrackKind::Visual) => media.info.video.is_some() && sound == 0,
            (Self::Media(media), TrackKind::Audio) => sound < media.info.sound_count(),
            (Self::Text, kind) => kind == TrackKind::Visual && sound == 0,
        }
    }
}

impl Project {
    pub(crate) fn source(&self, media: MediaId, text: bool) -> Result<Source<'_>, EditError> {
        if text {
            return Ok(Source::Text);
        }
        let media = self
            .find_media(media)
            .ok_or(EditError::UnknownMedia(media))?;
        Ok(Source::Media(media))
    }

    pub(crate) fn source_of(&self, clip: &Clip) -> Result<Source<'_>, EditError> {
        self.source(clip.media_id, clip.text.is_some())
    }

    /// เฟรมถัดจากคลิปสุดท้าย เท่ากับความยาวของ Timeline
    pub fn end(&self) -> Frame {
        let ends = self.tracks.iter().filter_map(|t| t.clips.last());
        ends.map(Clip::end).max().unwrap_or(0)
    }

    pub fn find_clip(&self, id: ClipId) -> Option<&Clip> {
        self.tracks
            .iter()
            .flat_map(|t| &t.clips)
            .find(|c| c.id == id)
    }

    /// คลิปภาพที่มองเห็น ณ เฟรมนั้น และเฟรมแรกที่คำตอบอาจเปลี่ยน
    pub fn visual_at(&self, frame: Frame) -> (Option<&Clip>, Frame) {
        let mut until = Frame::MAX;
        let visual = self.tracks.iter();
        let visual = visual.filter(|t| t.kind == TrackKind::Visual && !t.hidden);
        for track in visual.rev() {
            if let Some(clip) = track.clip_at(frame) {
                return (Some(clip), until.min(clip.end()));
            }
            let next = track.clips.iter().find(|c| c.start > frame);
            until = until.min(next.map_or(Frame::MAX, |c| c.start));
        }
        (None, until)
    }

    /// track เสียงที่ได้ยิน ตาม Mute และ Solo
    pub fn audible(&self) -> impl Iterator<Item = &Track> {
        let audio = || self.tracks.iter().filter(|t| t.kind == TrackKind::Audio);
        let solo = audio().any(|t| t.solo);
        audio().filter(move |t| !t.muted && (!solo || t.solo))
    }

    pub fn find_track(&self, id: TrackId) -> Option<&Track> {
        self.tracks.iter().find(|t| t.id == id)
    }

    /// ตรวจกฎทั้งหมดของ Timeline ใช้ตอนเปิดไฟล์และใน test
    pub fn check_timeline(&self) -> Result<(), String> {
        let rate = self.settings.frame_rate;
        let mut ids = std::collections::HashSet::new();
        if !GAIN_RANGE.contains(&self.master.gain_db) || !filters_ok(&self.master.filters) {
            return Err("the master has a bad filter".into());
        }
        if !markers_ok(&self.markers) {
            return Err("a marker is out of range".into());
        }
        if !folders_ok(self) {
            return Err("the media folders do not fit together".into());
        }
        for track in &self.tracks {
            if !track.mix_ok() {
                return Err(format!("track {} has a bad filter", track.id));
            }
            let mut previous_end = 0;
            for clip in &track.clips {
                let id = clip.id;
                if !ids.insert(id) {
                    return Err(format!("duplicate clip {id}"));
                }
                if clip.duration < 1 || clip.start < previous_end {
                    return Err(format!("clip {id} overlaps or is empty"));
                }
                let source = self
                    .source_of(clip)
                    .map_err(|_| format!("clip {id} has no media"))?;
                if let Some(text) = &clip.text
                    && !(text.check() && clip.media_id.is_nil() && clip.link.is_none())
                {
                    return Err(format!("clip {id} has a bad text"));
                }
                if !SPEED_RANGE.contains(&clip.speed)
                    || (source.is_still() && clip.speed != NORMAL_SPEED)
                {
                    return Err(format!("clip {id} has speed {}", clip.speed));
                }
                let available = source.available(clip.source_in, clip.speed, rate);
                if clip.source_in < Ticks(0) || clip.duration > available {
                    return Err(format!("clip {id} is outside its source"));
                }
                if !source.fits(track.kind, clip.sound) {
                    return Err(format!("clip {id} is on the wrong kind of track"));
                }
                let audio = track.kind == TrackKind::Audio;
                if !clip.values_ok(audio) {
                    return Err(format!("clip {id} has a bad value"));
                }
                let range = (
                    clip.start,
                    clip.duration,
                    clip.source_in,
                    clip.speed,
                    clip.media_id,
                );
                let linked = self.tracks.iter().flat_map(|t| &t.clips);
                if linked
                    .filter(|c| clip.link.is_some() && c.link == clip.link)
                    .any(|c| (c.start, c.duration, c.source_in, c.speed, c.media_id) != range)
                {
                    return Err(format!("clip {id} is out of step with its link"));
                }
                previous_end = clip.end();
            }
        }
        Ok(())
    }
}
