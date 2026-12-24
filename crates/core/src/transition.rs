//! Transition ระหว่างคลิป หรือที่ขอบของคลิปเดียว
//!
//! เก็บไว้กับคลิป: ที่ต้นคลิปถ้ามีคลิปก่อนหน้าติดกันจะคร่อมจุดตัด ใช้ภาพของทั้งสองคลิป
//! ถ้าไม่มีคลิปติดกัน อีกฝั่งคือความว่าง (เห็น track ล่างหรือพื้นดำ)
//! ความยาวจริงคิดใหม่จากตำแหน่งคลิปทุกครั้ง การย้ายหรือตัดคลิปจึงไม่ทำให้ข้อมูลผิด

use crate::Project;
use crate::edit::Edge;
use crate::effect::ParamSpec;
use crate::media::MediaKind;
use crate::timeline::{Clip, ClipId, Frame, Track, at_normal, available_frames};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum TransitionKind {
    CrossDissolve,
    FadeIn,
    FadeOut,
    DipToBlack,
    DipToWhite,
    Wipe,
    Slide,
    Zoom,
    Blur,
}

/// คำอธิบาย Transition หน้าจอสร้างช่องปรับจากคำอธิบายนี้
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct TransitionSpec {
    pub kind: TransitionKind,
    pub label: &'static str,
    pub description: &'static str,
    pub params: Vec<ParamSpec>,
    /// ใช้ได้เฉพาะขอบนี้ ถ้าไม่ระบุใช้ได้ทั้งสองขอบ
    pub only: Option<Edge>,
}

impl TransitionKind {
    pub const ALL: [Self; 9] = [
        Self::CrossDissolve,
        Self::FadeIn,
        Self::FadeOut,
        Self::DipToBlack,
        Self::DipToWhite,
        Self::Wipe,
        Self::Slide,
        Self::Zoom,
        Self::Blur,
    ];

    /// ใช้ภาพของสองคลิปเมื่อมีคลิปติดกัน Fade อยู่ในคลิปเดียวเสมอ
    pub fn crosses(self) -> bool {
        !matches!(self, Self::FadeIn | Self::FadeOut)
    }

    /// แบบที่ใช้กับเสียง: จุดตัดที่ภาพสองคลิปผสมกันคือ Crossfade
    pub fn for_audio(self) -> Self {
        match self {
            Self::FadeIn | Self::FadeOut => self,
            _ => Self::CrossDissolve,
        }
    }

    /// ขอบเดียวที่ใช้ได้
    pub fn only(self) -> Option<Edge> {
        match self {
            Self::FadeIn => Some(Edge::Start),
            Self::FadeOut => Some(Edge::End),
            _ => None,
        }
    }

    pub fn spec(self) -> TransitionSpec {
        use ParamSpec as P;
        let direction = || {
            P::choice(
                "direction",
                "ทิศทาง",
                &["ซ้ายไปขวา", "ขวาไปซ้าย", "บนลงล่าง", "ล่างขึ้นบน"],
            )
        };
        let motion = || P::choice("motion", "การเคลื่อนที่", &["นุ่มนวล", "คงที่"]);
        let (label, description, params) = match self {
            Self::CrossDissolve => ("Cross Dissolve", "ภาพเดิมจางไปพร้อมกับภาพใหม่ที่ชัดขึ้น", vec![]),
            Self::FadeIn => ("Fade In", "ค่อยๆ ปรากฏจากความว่างที่ต้นคลิป", vec![]),
            Self::FadeOut => ("Fade Out", "ค่อยๆ หายไปที่ท้ายคลิป", vec![]),
            Self::DipToBlack => ("Dip to Black", "มืดเป็นสีดำก่อนขึ้นภาพใหม่", vec![]),
            Self::DipToWhite => ("Dip to White", "สว่างเป็นสีขาวก่อนขึ้นภาพใหม่", vec![]),
            Self::Wipe => (
                "Wipe",
                "กวาดภาพใหม่ทับภาพเดิม",
                vec![
                    direction(),
                    P::number("softness", "ความนุ่มของขอบ", "%", (0.0, 100.0, 10.0), 1.0),
                    motion(),
                ],
            ),
            Self::Slide => (
                "Slide",
                "ภาพใหม่เลื่อนเข้ามาดันภาพเดิมออก",
                vec![direction(), motion()],
            ),
            Self::Zoom => (
                "Zoom",
                "ขยายภาพเดิมแล้วเปลี่ยนเป็นภาพใหม่",
                vec![
                    P::number("amount", "การขยาย", "%", (5.0, 400.0, 60.0), 1.0),
                    motion(),
                ],
            ),
            Self::Blur => (
                "Blur",
                "เบลอภาพเดิมจนเปลี่ยนเป็นภาพใหม่แล้วคมขึ้น",
                vec![P::number("radius", "รัศมี", "px", (1.0, 200.0, 40.0), 1.0).px()],
            ),
        };
        TransitionSpec {
            kind: self,
            label,
            description,
            params,
            only: self.only(),
        }
    }

    fn param(self, key: &str) -> Option<ParamSpec> {
        self.spec().params.into_iter().find(|p| p.key == key)
    }
}

pub fn catalog() -> Vec<TransitionSpec> {
    TransitionKind::ALL.iter().map(|k| k.spec()).collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Transition {
    pub kind: TransitionKind,
    /// ความยาวที่ต้องการ ความยาวจริงสั้นลงได้ถ้าคลิปสั้น
    #[ts(type = "number")]
    pub duration: Frame,
    /// ค่าที่ไม่มีในไฟล์ใช้ค่าเริ่มต้น
    #[serde(default)]
    #[ts(as = "BTreeMap<String, f64>")]
    pub params: BTreeMap<String, f64>,
}

/// ยาวที่สุดที่ตั้งได้ (เฟรม) กันค่าผิดปกติจากไฟล์
pub const MAX_DURATION: Frame = 100_000;

impl Transition {
    pub fn new(kind: TransitionKind, duration: Frame) -> Self {
        let params = kind.spec().params.into_iter();
        Self {
            kind,
            duration: duration.clamp(1, MAX_DURATION),
            params: params.map(|p| (p.key.to_owned(), p.default)).collect(),
        }
    }

    /// ค่าที่ไม่รู้จักเป็น 0
    pub fn value(&self, key: &str) -> f64 {
        let default = || self.kind.param(key).map_or(0.0, |s| s.default);
        self.params.get(key).copied().unwrap_or_else(default)
    }

    pub fn choice(&self, key: &str) -> usize {
        self.value(key).round().max(0.0) as usize
    }

    /// คืน false ถ้าไม่มีค่าชื่อนั้น ค่านอกช่วงถูกจำกัด
    pub(crate) fn set(&mut self, key: &str, value: f64) -> bool {
        let Some(spec) = self.kind.param(key) else {
            return false;
        };
        if value.is_finite() {
            let value = value.clamp(spec.min, spec.max);
            let value = if spec.is_choice() {
                value.round()
            } else {
                value
            };
            self.params.insert(key.to_owned(), value);
        }
        true
    }

    pub fn check(&self, edge: Edge) -> bool {
        (1..=MAX_DURATION).contains(&self.duration)
            && self.kind.only().is_none_or(|only| only == edge)
            && self.params.iter().all(|(key, value)| {
                self.kind.param(key).is_some_and(|spec| {
                    spec.range().contains(value) && (!spec.is_choice() || value.fract() == 0.0)
                })
            })
    }
}

/// Transition ที่ขอบทั้งสองของคลิป
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Transitions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub start: Option<Transition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub end: Option<Transition>,
}

impl Transitions {
    pub fn is_empty(&self) -> bool {
        self.start.is_none() && self.end.is_none()
    }

    /// ใช้กับคลิปเสียงได้
    pub fn for_audio(&self) -> bool {
        let both = [&self.start, &self.end].into_iter().flatten();
        both.into_iter().all(|t| t.kind.for_audio() == t.kind)
    }

    pub fn check(&self) -> bool {
        self.start.as_ref().is_none_or(|t| t.check(Edge::Start))
            && self.end.as_ref().is_none_or(|t| t.check(Edge::End))
    }

    pub fn at(&self, edge: Edge) -> Option<&Transition> {
        match edge {
            Edge::Start => self.start.as_ref(),
            Edge::End => self.end.as_ref(),
        }
    }

    pub fn at_mut(&mut self, edge: Edge) -> &mut Option<Transition> {
        match edge {
            Edge::Start => &mut self.start,
            Edge::End => &mut self.end,
        }
    }

    pub(crate) fn retimed(&self, convert: impl Fn(Frame) -> Frame) -> Self {
        let one = |t: &Option<Transition>| {
            t.clone().map(|t| Transition {
                duration: convert(t.duration).clamp(1, MAX_DURATION),
                ..t
            })
        };
        Self {
            start: one(&self.start),
            end: one(&self.end),
        }
    }
}

/// Transition พร้อมช่วงที่ทำงานจริงบน Timeline
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Active<'a> {
    pub transition: &'a Transition,
    pub edge: Edge,
    /// คลิปที่กำลังหายไป
    pub from: Option<&'a Clip>,
    /// คลิปที่กำลังมา
    pub to: Option<&'a Clip>,
    pub start: Frame,
    pub end: Frame,
}

impl Active<'_> {
    /// 0 คือเห็นแต่ `from` 1 คือเห็นแต่ `to`
    /// Fade เริ่มที่ว่างสนิทพอดีและจบที่ว่างสนิทพอดี ส่วนแบบคร่อมจุดตัดไม่ซ้ำภาพนอกช่วง
    pub fn progress(&self, frame: Frame) -> f64 {
        let (i, n) = ((frame - self.start) as f64, (self.end - self.start) as f64);
        match (self.from, self.to) {
            (None, _) => i / n,
            (_, None) => (i + 1.0) / n,
            _ => (i + 1.0) / (n + 1.0),
        }
        .clamp(0.0, 1.0)
    }
}

impl Track {
    /// คลิปที่ `index` มี Transition ที่ต้นซึ่งใช้ภาพของคลิปก่อนหน้าด้วย
    fn joined(&self, index: usize) -> bool {
        let crosses = self
            .clips
            .get(index)
            .and_then(|c| c.transitions.start.as_ref())
            .is_some_and(|t| t.kind.crosses());
        crosses && index > 0 && self.clips[index - 1].end() == self.clips[index].start
    }

    /// ส่วนของคลิปที่ Transition ฝั่ง `edge` ใช้ได้ ถ้ามีทั้งสองฝั่งได้ฝั่งละครึ่ง
    fn room(&self, index: usize, edge: Edge) -> Frame {
        let clip = &self.clips[index];
        let other = match edge {
            Edge::Start => clip.transitions.end.is_some() || self.joined(index + 1),
            Edge::End => clip.transitions.start.is_some(),
        };
        if other {
            clip.duration / 2
        } else {
            clip.duration
        }
    }

    pub fn start_transition(&self, index: usize) -> Option<Active<'_>> {
        let clip = self.clips.get(index)?;
        let transition = clip.transitions.start.as_ref()?;
        let room = self.room(index, Edge::Start);
        let (from, before, after) = if self.joined(index) {
            let before = (transition.duration / 2).min(self.room(index - 1, Edge::End));
            let after = transition.duration - transition.duration / 2;
            (Some(&self.clips[index - 1]), before, after.min(room))
        } else {
            (None, 0, transition.duration.min(room))
        };
        (before + after > 0).then_some(Active {
            transition,
            edge: Edge::Start,
            from,
            to: Some(clip),
            start: clip.start - before,
            end: clip.start + after,
        })
    }

    pub fn end_transition(&self, index: usize) -> Option<Active<'_>> {
        let clip = self.clips.get(index)?;
        let transition = clip.transitions.end.as_ref()?;
        // จุดตัดเดียวกันมีได้แบบเดียว แบบที่คร่อมจุดตัดมาก่อน
        if self.joined(index + 1) {
            return None;
        }
        let length = transition.duration.min(self.room(index, Edge::End));
        (length > 0).then_some(Active {
            transition,
            edge: Edge::End,
            from: Some(clip),
            to: None,
            start: clip.end() - length,
            end: clip.end(),
        })
    }

    /// Transition ที่ทำงาน ณ เฟรมนั้น มีได้ไม่เกินหนึ่ง
    pub fn transition_at(&self, frame: Frame) -> Option<Active<'_>> {
        let index = self
            .clips
            .partition_point(|c| c.start <= frame)
            .checked_sub(1)?;
        [
            self.start_transition(index),
            self.end_transition(index),
            self.start_transition(index + 1),
        ]
        .into_iter()
        .flatten()
        .find(|a| (a.start..a.end).contains(&frame))
    }

    pub fn transitions(&self) -> impl Iterator<Item = Active<'_>> {
        (0..self.clips.len())
            .flat_map(|i| [self.start_transition(i), self.end_transition(i)])
            .flatten()
    }

    /// คลิปทั้งหมดที่ต้องใช้ภาพ ณ เฟรมนั้น จากชั้นล่างขึ้นบน
    pub fn clips_shown(&self, frame: Frame) -> Vec<&Clip> {
        match self.transition_at(frame) {
            Some(a) => [a.from, a.to].into_iter().flatten().collect(),
            None => self.clip_at(frame).into_iter().collect(),
        }
    }

    /// เฟรมแรกที่ต้องใช้ภาพของคลิปนี้ อาจก่อนต้นคลิปถ้ามี Transition คร่อมจุดตัด
    pub fn first_shown(&self, index: usize) -> Frame {
        let start = self.clips[index].start;
        self.start_transition(index)
            .map_or(start, |a| a.start.min(start))
    }
}

/// Transition หนึ่งจุดสำหรับหน้าจอ คำนวณใน Rust ที่เดียว
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct TransitionView {
    #[ts(type = "string")]
    pub clip: ClipId,
    pub edge: Edge,
    /// คลิปก่อนหน้าที่ใช้ภาพร่วมกัน
    #[ts(type = "string | null")]
    pub previous: Option<ClipId>,
    #[ts(type = "number")]
    pub start: Frame,
    #[ts(type = "number")]
    pub end: Frame,
    /// จำนวนเฟรมที่ต้องค้างภาพแรกของคลิปนี้ (เสียงคือเงียบ) เพราะไฟล์ไม่มีเนื้อหาก่อนจุดเริ่มพอ
    #[ts(type = "number")]
    pub held_before: Frame,
    /// จำนวนเฟรมที่ต้องค้างภาพสุดท้ายของคลิปก่อนหน้า (เสียงคือเงียบ) เพราะไฟล์หมดก่อน
    #[ts(type = "number")]
    pub held_after: Frame,
}

impl Project {
    pub fn transition_views(&self) -> Vec<TransitionView> {
        let rate = self.settings.frame_rate;
        let views = self
            .tracks
            .iter()
            .flat_map(Track::transitions)
            .filter_map(|a| {
                let clip = a.to.filter(|_| a.edge == Edge::Start).or(a.from)?;
                let moving = |c: &&Clip| {
                    self.find_media(c.media_id)
                        .is_some_and(|m| m.info.kind != MediaKind::Image)
                };
                let (mut held_before, mut held_after) = (0, 0);
                if let (Some(from), Some(to)) = (a.from, a.to) {
                    if moving(&to) {
                        let spare = rate.frames(at_normal(to.source_in, to.speed));
                        held_before = (to.start - a.start - spare).max(0);
                    }
                    if let Some(media) = self.find_media(from.media_id).filter(|_| moving(&from)) {
                        let most = available_frames(media, from.source_in, from.speed, rate);
                        held_after = (a.end - from.start - most).max(0);
                    }
                }
                Some(TransitionView {
                    clip: clip.id,
                    edge: a.edge,
                    previous: a.from.filter(|c| c.id != clip.id).map(|c| c.id),
                    start: a.start,
                    end: a.end,
                    held_before,
                    held_after,
                })
            });
        views.collect()
    }
}
