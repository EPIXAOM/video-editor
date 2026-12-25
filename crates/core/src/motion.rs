//! การเคลื่อนไหวที่เก็บไว้ใช้ซ้ำ และการแก้ Keyframe หลายตัวพร้อมกัน
//!
//! การเคลื่อนไหวจำขนาดภาพ อัตราเฟรม และความยาวของคลิปที่สร้างไว้ด้วย
//! จึงใช้กับโปรเจกต์และคลิปที่ต่างออกไปได้โดยจังหวะและระยะยังเหมือนเดิม

use crate::edit::effect_param;
use crate::effect::{Effect, EffectId, valid_interpolation};
use crate::media::FrameRate;
use crate::timeline::{Clip, Frame};
use crate::transform::{Param, ParamKind};
use crate::{EditError, Settings};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use ts_rs::TS;

/// ไกลกว่าโปรเจกต์จริงทุกงาน แต่คำนวณเวลาได้โดยตัวเลขไม่ล้น
const MAX_FRAME: Frame = 100_000_000;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Motion {
    pub width: u32,
    pub height: u32,
    pub frame_rate: FrameRate,
    /// ความยาวของคลิปที่สร้าง
    #[ts(type = "number")]
    pub duration: Frame,
    /// เฉพาะค่าภาพที่มี Keyframe ว่างได้ถ้าคลิปมีแต่ Effect
    #[ts(as = "std::collections::HashMap<ParamKind, Param>")]
    pub params: BTreeMap<ParamKind, Param>,
}

/// จุดบนคลิปที่วาง Keyframe
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Placement {
    /// ห่างจากต้นคลิปเท่าคลิปที่สร้าง
    #[default]
    Start,
    /// Keyframe สุดท้ายอยู่เฟรมสุดท้ายของคลิป
    End,
    /// ยืดหรือหดตามความยาวคลิป
    Stretch,
    /// Keyframe แรกอยู่ที่เฟรมนี้ของ Timeline
    Playhead {
        #[ts(type = "number")]
        frame: Frame,
    },
}

/// ค่าหนึ่งค่าของคลิป
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum KeyTarget {
    Transform {
        param: ParamKind,
    },
    Effect {
        #[ts(type = "string")]
        effect: EffectId,
        key: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct KeyRef {
    pub target: KeyTarget,
    /// นับจากต้นคลิป
    #[ts(type = "number")]
    pub frame: Frame,
}

/// Keyframe จากไฟล์ที่มาจากที่ใดก็ได้ อยู่ในช่วงที่คำนวณได้
pub fn keys_ok(param: &Param) -> bool {
    param
        .keyframes
        .iter()
        .all(|k| k.frame.abs() <= MAX_FRAME && valid_interpolation(k.interpolation))
}

const CROPS: [ParamKind; 4] = [
    ParamKind::CropLeft,
    ParamKind::CropTop,
    ParamKind::CropRight,
    ParamKind::CropBottom,
];

/// ค่าที่คลิปอยู่เมื่อไม่ได้เคลื่อนไหว: ปลายของการเคลื่อนไหวข้างที่ใกล้ค่าปกติกว่า
/// เลื่อนเข้าจากซ้ายคือค่าสุดท้าย ส่วนการซูมที่เริ่มจากขนาดปกติคือค่าแรก
fn rest(param: &Param, normal: f64) -> f64 {
    match (param.keyframes.first(), param.keyframes.last()) {
        (Some(first), Some(last)) => {
            if (first.value - normal).abs() < (last.value - normal).abs() {
                first.value
            } else {
                last.value
            }
        }
        _ => param.value,
    }
}

/// ค่าที่คลิปอยู่ ถ้าคลิปมีการเคลื่อนไหวชุดเดียวกันอยู่แล้ว ใช้ปลายข้างเดียวกับ `next`
/// ใช้ชุดเดิมซ้ำกี่ครั้งจึงได้ผลเท่าเดิม ไม่เลื่อนหรือขยายสะสม
fn place_of(target: &Param, next: &Param, normal: f64, adds: bool) -> f64 {
    let anchor = rest(next, normal);
    let values = |p: &Param| p.keyframes.iter().map(|k| k.value).collect::<Vec<_>>();
    let (old, new) = (values(target), values(next));
    if let Some(index) = new.iter().position(|v| *v == anchor)
        && old.len() == new.len()
    {
        let at = old[index];
        let same = old.iter().zip(&new).all(|(o, n)| {
            let expected = if adds {
                n + at - anchor
            } else {
                n * at / anchor
            };
            (o - expected).abs() < 1e-6 * (1.0 + expected.abs())
        });
        if same {
            return at;
        }
    }
    rest(target, normal)
}

impl Motion {
    pub fn of(clip: &Clip, settings: &Settings) -> Self {
        let animated = |k: ParamKind| !clip.transform.param(k).keyframes.is_empty();
        // ขอบที่ตัดทำงานเป็นชุด เก็บขอบที่ไม่ขยับไปด้วย
        let crops = CROPS.into_iter().any(animated);
        let kept = |k: &ParamKind| animated(*k) || (crops && CROPS.contains(k));
        let params = ParamKind::ALL.into_iter().filter(kept);
        Self {
            width: settings.width,
            height: settings.height,
            frame_rate: settings.frame_rate,
            duration: clip.duration,
            params: params
                .map(|k| (k, clip.transform.param(k).clone()))
                .collect(),
        }
    }

    pub fn check(&self) -> bool {
        let settings = Settings {
            width: self.width,
            height: self.height,
            frame_rate: self.frame_rate,
            sample_rate: 48_000,
        };
        settings.validate().is_ok()
            && (1..=MAX_FRAME).contains(&self.duration)
            && self
                .params
                .iter()
                .all(|(kind, param)| param.check(&kind.range()) && keys_ok(param))
    }

    /// ใส่ค่าภาพลงคลิป `keep_place` คือเคลื่อนไหวรอบตำแหน่งและขนาดที่คลิปอยู่
    fn put(&self, clip: &mut Clip, settings: &Settings, keep_place: bool) {
        for (&kind, param) in &self.params {
            let (normal, range) = (kind.default_value(), kind.range());
            let target = clip.transform.param_mut(kind);
            let mut next = param.clone();
            match kind {
                ParamKind::X => {
                    next.scale(f64::from(settings.width) / f64::from(self.width), &range)
                }
                ParamKind::Y => {
                    next.scale(f64::from(settings.height) / f64::from(self.height), &range)
                }
                _ => {}
            }
            // คลิปที่ยังไม่ได้จัดวางได้การเคลื่อนไหวเหมือนตอนสร้างทุกค่า
            let mut place = rest(&next, normal);
            if keep_place && !target.is(normal) {
                let adds = matches!(kind, ParamKind::X | ParamKind::Y | ParamKind::Rotation);
                let (from, to) = (place, place_of(target, &next, normal, adds));
                match kind {
                    _ if adds => {
                        place = to;
                        next.offset(to - from, &range);
                    }
                    ParamKind::Scale | ParamKind::Opacity if from > 0.0 && to > 0.0 => {
                        place = to;
                        next.scale(to / from, &range);
                    }
                    _ => {}
                }
            }
            next.value = place;
            *target = next;
        }
    }
}

/// Preset หนึ่งชุดที่กำลังจะใส่ลงคลิป
pub(crate) struct Look<'a> {
    pub effects: &'a [Effect],
    pub motion: Option<&'a Motion>,
    pub placement: Placement,
    pub replace: bool,
    pub keep_place: bool,
}

impl Look<'_> {
    pub fn check(&self) -> bool {
        let effects = self.effects.iter();
        let mut keys = effects.clone().flat_map(|e| e.params.values());
        effects.clone().all(Effect::check)
            && keys.all(keys_ok)
            && self.motion.is_none_or(Motion::check)
    }

    pub fn put(&self, clip: &mut Clip, settings: &Settings) {
        let mut effects: Vec<Effect> = self.effects.iter().map(Effect::renewed).collect();
        let mut motion = self.motion.cloned();
        let rate = settings.frame_rate;
        let made_at = motion.as_ref().map_or(rate, |m| m.frame_rate);
        let convert = |f: Frame| rate.nearest(made_at, f);

        let moving = motion.iter().flat_map(|m| m.params.values());
        let params = effects.iter().flat_map(|e| e.params.values()).chain(moving);
        let frames = params.flat_map(|p| p.keyframes.iter().map(|k| k.frame));
        let (first, last) = frames.fold((Frame::MAX, Frame::MIN), |(a, b), f| (a.min(f), b.max(f)));
        if first <= last {
            let end = clip.duration - 1;
            let old_end = motion.as_ref().map_or(last, |m| m.duration - 1);
            let place = |f: Frame| match self.placement {
                Placement::Start => convert(f),
                Placement::End => convert(f) - convert(last) + end,
                Placement::Playhead { frame } => {
                    let at = frame.saturating_sub(clip.start).clamp(0, end);
                    convert(f) - convert(first) + at
                }
                Placement::Stretch if old_end > 0 => {
                    let scaled = 2 * i128::from(f) * i128::from(end) + i128::from(old_end);
                    scaled.div_euclid(2 * i128::from(old_end)) as Frame
                }
                Placement::Stretch => convert(f),
            };
            let moving = motion.iter_mut().flat_map(|m| m.params.values_mut());
            let own = effects.iter_mut().flat_map(Effect::params_mut);
            own.chain(moving).for_each(|p| p.retime(&place));
        }
        // การเคลื่อนไหวอย่างเดียวไม่แตะ Effect ที่คลิปมีอยู่
        if self.replace && !effects.is_empty() {
            clip.effects.clear();
        }
        clip.effects.extend(effects);
        if let Some(motion) = motion {
            motion.put(clip, settings, self.keep_place);
        }
    }
}

fn param_of<'a>(clip: &'a mut Clip, target: &KeyTarget) -> Result<&'a mut Param, EditError> {
    match target {
        KeyTarget::Transform { param } => Ok(clip.transform.param_mut(*param)),
        KeyTarget::Effect { effect, key } => {
            let mut effects = clip.effects.iter_mut();
            let found = effects.find(|e| e.id == *effect);
            let found = found.ok_or(EditError::UnknownEffect(*effect))?;
            Ok(effect_param(found, key)?.0)
        }
    }
}

/// ทำกับแต่ละค่าที่มี Keyframe ใน `keys` หนึ่งครั้ง พร้อมตำแหน่งที่เลือกของค่านั้น
fn each_param(
    clip: &mut Clip,
    keys: &[KeyRef],
    mut change: impl FnMut(&mut Param, &BTreeSet<Frame>),
) -> Result<(), EditError> {
    let mut done: Vec<&KeyTarget> = Vec::new();
    for key in keys {
        if done.contains(&&key.target) {
            continue;
        }
        done.push(&key.target);
        let same = keys.iter().filter(|k| k.target == key.target);
        let frames = same.map(|k| k.frame).collect();
        change(param_of(clip, &key.target)?, &frames);
    }
    Ok(())
}

/// เลื่อนพร้อมกันโดยไม่ให้ตัวใดหลุดนอกคลิป ตัวที่ไม่ได้เลือกแต่อยู่ตรงปลายทางถูกแทน
pub(crate) fn move_keys(clip: &mut Clip, keys: &[KeyRef], by: Frame) -> Result<(), EditError> {
    let frames = || keys.iter().map(|k| k.frame);
    let (Some(first), Some(last)) = (frames().min(), frames().max()) else {
        return Err(EditError::NoChange);
    };
    let back = first.saturating_neg().min(0);
    let forward = (clip.duration - 1).saturating_sub(last).max(0);
    let by = by.clamp(back, forward);
    each_param(clip, keys, |param, frames| param.move_keys(frames, by))
}

pub(crate) fn remove_keys(clip: &mut Clip, keys: &[KeyRef]) -> Result<(), EditError> {
    each_param(clip, keys, Param::remove_keys)
}

pub(crate) fn ease_keys(
    clip: &mut Clip,
    keys: &[KeyRef],
    interpolation: crate::transform::Interpolation,
) -> Result<(), EditError> {
    each_param(clip, keys, |param, frames| {
        for &frame in frames {
            param.set_interpolation_at(frame, interpolation);
        }
    })
}
