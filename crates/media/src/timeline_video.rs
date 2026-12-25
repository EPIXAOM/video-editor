//! ภาพของ Timeline ทีละเฟรม ใช้ร่วมกันทั้ง Preview และ Export
//!
//! track ภาพทุก track ที่ไม่ได้ซ่อนถูกถอดรหัสเป็นชั้นโปร่งใสขนาดเท่าภาพผลลัพธ์
//! (ภาพอยู่กลางชั้นแบบพอดีกรอบเหมือน v0.1) แล้วซ้อนจาก track ล่างขึ้นบนด้วย `ve_render`
//! ตำแหน่ง ขนาด การหมุน การตัดขอบ และความทึบของแต่ละคลิปคิด ณ เฟรมนั้นจาก Keyframe

use crate::decode::{FrameSize, FrameStream};
use crate::{FfmpegTools, MediaError, Result, proxy};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use ve_core::color;
use ve_core::effect::EffectKind;
use ve_core::media::FrameRate;
use ve_core::media::MediaKind;
use ve_core::text::{Motion, Text, TextMotion};
use ve_core::timeline::{Clip, ClipId, Frame, Track, TrackId, TrackKind, available_frames};
use ve_core::transition::{Active, TransitionKind};
use ve_core::{Project, Ticks};
use ve_render::{Compositor, Effect, EffectPass, Grade, Layer, Mix, Placement, Transition, Wheel};

/// เปิดคลิปถัดไปล่วงหน้าเท่านี้เฟรม เพราะการเปิดไฟล์และหา keyframe ใช้เวลา
const PREOPEN: Frame = 90;

struct Source {
    clip: Clip,
    stream: FrameStream,
    /// เฟรมบน Timeline ที่จะอ่านครั้งถัดไป
    at: Frame,
    /// จำนวนเฟรมที่ต้องค้างภาพแรก เพราะไฟล์ไม่มีเนื้อหาก่อนจุดเริ่มของคลิปพอสำหรับ Transition
    hold: Frame,
    /// เฟรมล่าสุด ใช้ค้างภาพเมื่อภาพในไฟล์หมดก่อน
    last: Vec<u8>,
}

/// ตัวอ่านของ track ภาพหนึ่ง track ปกติเปิดหนึ่งคลิป ระหว่าง Transition เปิดสองคลิป
/// และเปิดคลิปถัดไปรอไว้
struct TrackReader {
    track: TrackId,
    sources: Vec<Source>,
    /// คลิปที่อ่านไม่ได้ จะมองไม่เห็นโดยไม่ลองซ้ำทุกเฟรม
    broken: HashSet<ClipId>,
}

impl TrackReader {
    fn new(track: TrackId) -> Self {
        Self {
            track,
            sources: Vec::new(),
            broken: HashSet::new(),
        }
    }
}

/// เทียบก่อนและหลังปรับสีใน Preview: ส่วนซ้ายของจอแสดงภาพที่ยังไม่ผ่าน Color
/// ตั้งค่าได้ระหว่างเล่นโดยไม่ต้องเปิดไฟล์ใหม่ Export ไม่ใช้ค่านี้
#[derive(Debug, Clone, Default)]
pub struct Compare(Arc<AtomicU32>);

impl Compare {
    const WHOLE: u32 = 10_000;

    /// `split` 0 คือปิด 1 คือทั้งจอเป็นภาพก่อนปรับ
    pub fn set(&self, split: f64) {
        let value = (split.clamp(0.0, 1.0) * f64::from(Self::WHOLE)).round() as u32;
        self.0.store(value, Ordering::Relaxed);
    }

    /// จำนวนพิกเซลจากซ้าย เป็นเลขคู่เพราะสีใช้ร่วมกันสองพิกเซล
    fn columns(&self, width: u32) -> usize {
        let part = f64::from(self.0.load(Ordering::Relaxed)) / f64::from(Self::WHOLE);
        ((f64::from(width) * part / 2.0).round() * 2.0) as usize
    }
}

/// ข้อความที่วาดแล้ว ใช้ซ้ำทุกเฟรมจนกว่ารูปแบบหรือจำนวนอักษรที่พิมพ์แล้วจะเปลี่ยน
struct Drawn {
    clip: ClipId,
    text: Text,
    typed: usize,
    layer: Vec<u8>,
}

pub struct TimelineVideo {
    tools: FfmpegTools,
    project: Arc<Project>,
    size: FrameSize,
    position: Frame,
    readers: Vec<TrackReader>,
    texts: Vec<Drawn>,
    compositor: Compositor,
    /// ชั้นของเฟรมล่าสุดเรียงจาก track ล่างขึ้นบน
    layers: Vec<u8>,
    /// track และคลิปของแต่ละชั้นใน `layers`
    shown: Vec<(TrackId, Clip)>,
    /// แจ้งปัญหาของการ์ดจอครั้งเดียว
    render_failed: bool,
    proxies: Option<PathBuf>,
    compare: Compare,
}

impl TimelineVideo {
    pub fn new(
        tools: FfmpegTools,
        project: Arc<Project>,
        size: FrameSize,
        position: Frame,
    ) -> Self {
        Self {
            tools,
            project,
            size,
            position,
            readers: Vec::new(),
            texts: Vec::new(),
            compositor: Compositor::new(),
            layers: Vec::new(),
            shown: Vec::new(),
            render_failed: false,
            proxies: None,
            compare: Compare::default(),
        }
    }

    /// โฟลเดอร์ของ Proxy ใช้กับ Preview เท่านั้น Export ต้องไม่เรียก
    #[must_use]
    pub fn with_proxies(mut self, dir: Option<PathBuf>) -> Self {
        self.proxies = dir;
        self
    }

    /// ใช้กับ Preview เท่านั้น
    #[must_use]
    pub fn with_compare(mut self, compare: Compare) -> Self {
        self.compare = compare;
        self
    }

    /// เฟรมที่จะอ่านครั้งถัดไป
    pub fn position(&self) -> Frame {
        self.position
    }

    /// ต่อเฟรมถัดไปท้าย `out` เสมอ คลิปที่อ่านไม่ได้จะมองไม่เห็น พร้อมคืนสาเหตุครั้งเดียวต่อคลิป
    pub fn read_into(&mut self, out: &mut Vec<u8>) -> Result<()> {
        let project = self.project.clone();
        let visual: Vec<&Track> = project
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Visual && !t.hidden)
            .collect();
        // track ที่ถูกลบหรือซ่อนไม่ต้องอ่านต่อ
        self.readers
            .retain(|r| visual.iter().any(|t| t.id == r.track));
        self.layers.clear();
        self.shown.clear();
        let mut first_error = None;
        for track in visual {
            let index = match self.readers.iter().position(|r| r.track == track.id) {
                Some(index) => index,
                None => {
                    self.readers.push(TrackReader::new(track.id));
                    self.readers.len() - 1
                }
            };
            let mut wanted = track.clips_shown(self.position);
            wanted.retain(|c| !self.readers[index].broken.contains(&c.id));
            for clip in &wanted {
                let start = self.layers.len();
                let mut layers = std::mem::take(&mut self.layers);
                let result = match &clip.text {
                    Some(text) => self.draw_text(clip, text, &mut layers),
                    None => self.read_clip(index, clip, &wanted, &mut layers),
                };
                self.layers = layers;
                match result {
                    Ok(()) => self.shown.push((track.id, (*clip).clone())),
                    Err(e) => {
                        self.layers.truncate(start);
                        self.readers[index].broken.insert(clip.id);
                        first_error.get_or_insert(e);
                    }
                }
            }
            // เหลือตัวที่เพิ่งใช้และตัวที่เปิดรอไว้
            let position = self.position;
            self.readers[index].sources.retain(|s| s.at > position);
            self.preopen(index, track);
        }

        self.keep_shown_texts();
        let composed = self.compose(out);
        self.position += 1;
        match (first_error, composed) {
            (Some(e), _) => Err(e),
            (None, Err(e)) if !self.render_failed => {
                self.render_failed = true;
                Err(MediaError::Render(e.to_string()))
            }
            _ => Ok(()),
        }
    }

    /// ปิด FFmpeg ทุกตัวแต่เก็บภาพของเฟรมล่าสุดไว้ให้ `recompose` ใช้ต่อ
    /// ต้องเรียกเมื่อจะเก็บตัวนี้ไว้นาน เพราะ FFmpeg ที่เปิดค้างจะล็อกไฟล์สื่อ
    /// ถ้า `read_into` อีกครั้งจะเปิดไฟล์ใหม่จากตำแหน่งเดิม
    pub fn release(&mut self) {
        for reader in &mut self.readers {
            reader.sources.clear();
        }
    }

    /// วาดเฟรมล่าสุดใหม่ด้วยค่าภาพจาก `project` โดยไม่ถอดรหัสใหม่ ใช้ขณะลากค่าตอนหยุดเล่น
    /// คืน false และไม่เขียนอะไรถ้าคลิปที่เห็นเปลี่ยนจนต้องอ่านไฟล์ใหม่
    pub fn recompose(&mut self, project: Arc<Project>, out: &mut Vec<u8>) -> Result<bool> {
        let Some(frame) = self.position.checked_sub(1) else {
            return Ok(false);
        };
        let same_settings = project.settings == self.project.settings;
        let visible = project
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Visual && !t.hidden)
            .flat_map(|t| t.clips_shown(frame).into_iter().map(|c| (t.id, c)))
            .filter(|(_, c)| !self.readers.iter().any(|r| r.broken.contains(&c.id)));
        let mut clips = Vec::new();
        for (track, clip) in visible {
            let Some((_, old)) = self.shown.get(clips.len()).filter(|(t, _)| *t == track) else {
                return Ok(false);
            };
            let same_picture = (old.id, old.media_id, old.start, old.source_in, old.speed)
                == (
                    clip.id,
                    clip.media_id,
                    clip.start,
                    clip.source_in,
                    clip.speed,
                );
            if !same_picture || old.text.is_some() != clip.text.is_some() {
                return Ok(false);
            }
            clips.push((track, clip.clone()));
        }
        if !same_settings || clips.len() != self.shown.len() {
            return Ok(false);
        }
        self.shown = clips;
        self.project = project;
        self.position = frame;
        // ข้อความวาดใหม่ได้ทันทีโดยไม่ต้องอ่านไฟล์
        let layer_len = self.size.layer_len();
        for index in 0..self.shown.len() {
            let clip = self.shown[index].1.clone();
            if let Some(text) = &clip.text {
                let mut layer = Vec::with_capacity(layer_len);
                let drawn = self.draw_text(&clip, text, &mut layer);
                if let Err(e) = drawn {
                    self.position += 1;
                    return Err(e);
                }
                self.layers[index * layer_len..][..layer_len].copy_from_slice(&layer);
            }
        }
        self.keep_shown_texts();
        let composed = self.compose(out);
        self.position += 1;
        composed
            .map(|()| true)
            .map_err(|e| MediaError::Render(e.to_string()))
    }

    fn compose(&mut self, out: &mut Vec<u8>) -> std::result::Result<(), ve_render::RenderError> {
        let project = &self.project;
        let (width, height) = (self.size.width(), self.size.height());
        let layer_len = self.size.layer_len();
        let ratio = f64::from(width) / f64::from(project.settings.width);
        let luma = width as usize * height as usize;
        let rate = project.settings.frame_rate;
        let mut layers: Vec<Layer<'_>> = self
            .layers
            .chunks_exact(layer_len)
            .zip(&self.shown)
            .map(|(data, (_, clip))| {
                let (yuv, alpha) = data.split_at(layer_len - luma);
                let at = clip.transform.at(self.position - clip.start);
                let motion = self.motion(clip);
                let mut placement = Placement::centered(width, height);
                placement.center_x += (at.x * ratio + motion.dx * f64::from(height)) as f32;
                placement.center_y += (at.y * ratio + motion.dy * f64::from(height)) as f32;
                placement.scale_x = (at.scale / 100.0 * motion.scale) as f32;
                placement.scale_y = placement.scale_x;
                placement.rotation = at.rotation as f32;
                placement.crop = crop_of_layer(project, clip, self.size, at.crop);
                Layer {
                    yuv,
                    alpha: Some(alpha),
                    width,
                    height,
                    placement,
                    opacity: (at.opacity / 100.0 * motion.opacity) as f32,
                    effects: effects_at(clip, self.position - clip.start, ratio, rate),
                    // เฟรมบน Timeline เหมือนกันทั้ง Preview และ Export
                    seed: self.position.max(0) as u32,
                }
            })
            .collect();
        let transitions: Vec<Transition> = project
            .tracks
            .iter()
            .filter_map(|t| t.transition_at(self.position))
            .filter_map(|a| {
                let find = |clip: Option<&Clip>| {
                    let clip = clip?;
                    self.shown.iter().position(|(_, c)| c.id == clip.id)
                };
                let (from, to) = (find(a.from), find(a.to));
                from.or(to)?;
                let (mix, progress) = mix_at(&a, self.position, ratio);
                Some(Transition {
                    from,
                    to,
                    mix,
                    progress,
                })
            })
            .collect();
        let start = out.len();
        self.compositor
            .compose_with(width, height, &layers, &transitions, out)?;
        let columns = self.compare.columns(width);
        let graded = |e: &EffectPass| matches!(e.effect, Effect::Grade(_));
        if columns == 0 || !layers.iter().any(|l| l.effects.iter().any(graded)) {
            return Ok(());
        }
        for layer in &mut layers {
            layer.effects.retain(|e| !graded(e));
        }
        let mut before = Vec::new();
        self.compositor
            .compose_with(width, height, &layers, &transitions, &mut before)?;
        copy_left(&before, &mut out[start..], width as usize, luma, columns);
        Ok(())
    }

    /// Animation ของข้อความ ณ เฟรมปัจจุบัน คลิปอื่นไม่มี
    fn motion(&self, clip: &Clip) -> Motion {
        let text = clip.text.as_ref();
        text.map_or(Motion::STILL, |t| {
            t.motion_at(self.position - clip.start, clip.duration)
        })
    }

    fn draw_text(&mut self, clip: &Clip, text: &Text, out: &mut Vec<u8>) -> Result<()> {
        // Animation อื่นใช้ภาพเดิมแล้วย้ายหรือปรับความทึบ จึงไม่ต้องวาดใหม่
        let text = Text {
            enter: TextMotion::None,
            exit: TextMotion::None,
            enter_duration: 1,
            exit_duration: 1,
            ..text.clone()
        };
        let failed = |e: ve_text::TextError| MediaError::Render(e.to_string());
        let typed = ve_text::typed(&text, self.motion(clip).shown).map_err(failed)?;
        let same = |d: &Drawn| d.clip == clip.id && d.typed == typed && d.text == text;
        if let Some(drawn) = self.texts.iter().find(|d| same(d)) {
            out.extend_from_slice(&drawn.layer);
            return Ok(());
        }
        let (width, height) = (self.size.width(), self.size.height());
        let ratio = f64::from(width) / f64::from(self.project.settings.width);
        let mut layer = Vec::with_capacity(self.size.layer_len());
        ve_text::draw(&text, width, height, ratio, typed, &mut layer).map_err(failed)?;
        out.extend_from_slice(&layer);
        self.texts.retain(|d| d.clip != clip.id);
        self.texts.push(Drawn {
            clip: clip.id,
            text,
            typed,
            layer,
        });
        Ok(())
    }

    /// คืนหน่วยความจำของข้อความที่ผ่านไปแล้ว
    fn keep_shown_texts(&mut self) {
        let shown = &self.shown;
        self.texts
            .retain(|d| shown.iter().any(|(_, c)| c.id == d.clip));
    }

    /// ต่อภาพของคลิป ณ เฟรมปัจจุบันท้าย `out` ใช้ตัวอ่านเดิมถ้าอ่านต่อเนื่องกัน
    fn read_clip(
        &mut self,
        index: usize,
        clip: &Clip,
        wanted: &[&Clip],
        out: &mut Vec<u8>,
    ) -> Result<()> {
        let rate = self.project.settings.frame_rate;
        let position = self.position;
        let sources = &self.readers[index].sources;
        let ready = |s: &Source| s.at == position;
        let found = sources
            .iter()
            .position(|s| ready(s) && s.clip.id == clip.id)
            .or_else(|| {
                sources.iter().position(|s| {
                    ready(s)
                        && s.clip.continues_into(clip, rate)
                        // ตัวที่อีกฝั่งของ Transition ยังต้องใช้ยืมไม่ได้
                        && !wanted.iter().any(|w| w.id == s.clip.id)
                })
            });
        let mut source = match found {
            Some(at) => self.readers[index].sources.swap_remove(at),
            None => self.open(clip, position)?,
        };
        // ค่าภาพอาจเปลี่ยนโดยไม่ต้องเปิดไฟล์ใหม่
        source.clip = clip.clone();
        if source.hold > 0 && !source.last.is_empty() {
            source.hold -= 1;
            out.extend_from_slice(&source.last);
        } else {
            let start = out.len();
            let mut fresh = source.stream.read_into(out)?;
            // เริ่มอ่านตรงส่วนที่ไฟล์หมดแล้ว ถอยไปหาภาพสุดท้ายที่มี
            for back in [2, 10, 30] {
                if fresh || !source.last.is_empty() || position < clip.end() {
                    break;
                }
                source = self.open(
                    clip,
                    (self.last_frame(clip) - back).min(position).max(clip.start),
                )?;
                fresh = source.stream.read_into(out)?;
            }
            if fresh {
                source.last.clear();
                source.last.extend_from_slice(&out[start..]);
            } else if source.last.is_empty() {
                // ไม่มีภาพเลยแม้แต่เฟรมเดียว
                return Err(MediaError::NoFrame { seconds: 0.0 });
            } else {
                // ภาพในไฟล์สั้นกว่าเสียง หรือเป็นภาพนิ่ง: ค้างเฟรมสุดท้ายไว้
                out.extend_from_slice(&source.last);
            }
        }
        source.at = position + 1;
        self.readers[index].sources.push(source);
        Ok(())
    }

    /// เฟรมสุดท้ายบน Timeline ที่ไฟล์ยังมีเนื้อหา อาจเลยท้ายคลิปถ้าตัดท้ายไว้
    fn last_frame(&self, clip: &Clip) -> Frame {
        let rate = self.project.settings.frame_rate;
        let media = self.project.find_media(clip.media_id);
        let most = media.map_or(0, |m| available_frames(m, clip.source_in, clip.speed, rate));
        clip.start + most.max(clip.duration) - 1
    }

    /// เปิดคลิปให้พร้อมอ่านตั้งแต่เฟรม `at` ซึ่งอยู่นอกคลิปได้เมื่อมี Transition คร่อมจุดตัด
    fn open(&self, clip: &Clip, at: Frame) -> Result<Source> {
        let project = &self.project;
        let rate = project.settings.frame_rate;
        let media = project
            .find_media(clip.media_id)
            .ok_or_else(|| MediaError::BadProbe("clip without media".into()))?;
        let mut hold = 0;
        let stream = if media.info.kind == MediaKind::Image {
            FrameStream::still_layer(&self.tools, &media.path, self.size)?
        } else {
            let from = at.min(self.last_frame(clip));
            let time = |hold| clip.source_in.0 + clip.source_span(from + hold - clip.start, rate).0;
            while time(hold) < 0 {
                hold += 1;
            }
            let path = proxy::playable(self.proxies.as_deref(), media);
            let time = Ticks(time(hold));
            FrameStream::layer_at(&self.tools, &path, time, self.size, rate, clip.speed)?
        };
        Ok(Source {
            clip: clip.clone(),
            stream,
            at,
            hold,
            last: Vec::new(),
        })
    }

    fn preopen(&mut self, index: usize, track: &Track) {
        let after = track.clips.partition_point(|c| c.start <= self.position);
        let next = (after..track.clips.len()).find(|&i| track.first_shown(i) > self.position);
        let Some((clip, first)) = next.map(|i| (&track.clips[i], track.first_shown(i))) else {
            return;
        };
        if clip.text.is_some() {
            return;
        }
        let rate = self.project.settings.frame_rate;
        let known = |s: &Source| {
            s.clip.id == clip.id || (first == clip.start && s.clip.continues_into(clip, rate))
        };
        if first - self.position <= PREOPEN && !self.readers[index].sources.iter().any(known) {
            // ถ้าเปิดไม่ได้ จะลองและแจ้งสาเหตุอีกครั้งเมื่อถึงคลิปนั้น
            if let Ok(source) = self.open(clip, first) {
                self.readers[index].sources.push(source);
            }
        }
    }
}

/// คัดลอก `columns` พิกเซลซ้ายของภาพ YUV420 จาก `from` ไป `to`
fn copy_left(from: &[u8], to: &mut [u8], width: usize, luma: usize, columns: usize) {
    let half = width / 2;
    let planes = [
        (0..luma, width, columns),
        (luma..luma + luma / 4, half, columns / 2),
        (luma + luma / 4..luma + luma / 2, half, columns / 2),
    ];
    for (range, row, count) in planes {
        let rows = from[range.clone()].chunks_exact(row);
        for (source, target) in rows.zip(to[range].chunks_exact_mut(row)) {
            target[..count].copy_from_slice(&source[..count]);
        }
    }
}

/// วิธีรวมภาพและความคืบหน้าของ Transition ณ เฟรมนั้น
fn mix_at(active: &Active<'_>, frame: Frame, ratio: f64) -> (Mix, f32) {
    let t = active.transition;
    let direction = t.choice("direction") as u32;
    let percent = |key: &str| (t.value(key) / 100.0) as f32;
    let mix = match t.kind {
        TransitionKind::CrossDissolve | TransitionKind::FadeIn | TransitionKind::FadeOut => {
            Mix::Dissolve
        }
        TransitionKind::DipToBlack => Mix::Dip { color: [0.0; 3] },
        TransitionKind::DipToWhite => Mix::Dip { color: [1.0; 3] },
        TransitionKind::Wipe => Mix::Wipe {
            direction,
            softness: percent("softness"),
        },
        TransitionKind::Slide => Mix::Slide { direction },
        TransitionKind::Zoom => Mix::Zoom {
            amount: percent("amount"),
        },
        TransitionKind::Blur => Mix::Blur {
            radius: (t.value("radius") * ratio) as f32,
        },
    };
    let p = active.progress(frame) as f32;
    let moves = matches!(
        t.kind,
        TransitionKind::Wipe | TransitionKind::Slide | TransitionKind::Zoom
    );
    let smooth = moves && t.choice("motion") == 0;
    (mix, if smooth { p * p * (3.0 - 2.0 * p) } else { p })
}

/// การตัดขอบคิดจากขนาดของภาพในคลิป ไม่ใช่ทั้งชั้นซึ่งมีขอบโปร่งใส
/// ใช้ขนาดภาพจากการตรวจไฟล์ซึ่งถือว่าพิกเซลเป็นจัตุรัส
/// Effect ของคลิป ณ เฟรม `frame` นับจากต้นคลิป ค่าที่เป็นพิกเซลของ Project ย่อด้วย `ratio`
fn effects_at(clip: &Clip, frame: Frame, ratio: f64, rate: FrameRate) -> Vec<EffectPass> {
    clip.effects
        .iter()
        .filter_map(|e| {
            let intensity = e.intensity(frame) as f32;
            if intensity <= 0.0 {
                return None;
            }
            if e.kind == EffectKind::Grade {
                let grade = grade_at(e, frame);
                return (!grade.is_neutral()).then(|| EffectPass {
                    effect: Effect::Grade(Arc::new(grade)),
                    intensity,
                });
            }
            let v = |key: &str| e.value(key, frame);
            let px = |key: &str| (v(key) * ratio) as f32;
            let percent = |key: &str| (v(key) / 100.0) as f32;
            let effect = match e.kind {
                EffectKind::Blur => {
                    let direction = e.choice("direction");
                    Effect::Blur {
                        radius: px("radius"),
                        horizontal: direction != 2,
                        vertical: direction != 1,
                    }
                }
                EffectKind::Sharpen => Effect::Sharpen {
                    amount: percent("amount"),
                    radius: px("radius"),
                },
                EffectKind::Glow => Effect::Glow {
                    strength: percent("strength"),
                    threshold: percent("threshold"),
                    radius: px("radius"),
                },
                EffectKind::Shadow => {
                    // 0° คือขึ้นบน หมุนตามเข็มนาฬิกา 135° จึงเป็นขวาล่าง
                    let angle = v("angle").to_radians();
                    let distance = px("distance");
                    Effect::Shadow {
                        opacity: percent("opacity"),
                        dx: distance * angle.sin() as f32,
                        dy: -distance * angle.cos() as f32,
                        softness: px("softness"),
                    }
                }
                EffectKind::Wave => {
                    let seconds = frame as f64 * f64::from(rate.den) / f64::from(rate.num);
                    Effect::Wave {
                        amplitude: px("amplitude"),
                        wavelength: px("wavelength"),
                        phase: (v("speed") * seconds * std::f64::consts::TAU) as f32,
                        vertical: e.choice("direction") == 1,
                    }
                }
                EffectKind::Noise => Effect::Noise {
                    amount: percent("amount"),
                    color: e.choice("color") == 1,
                },
                EffectKind::Grain => Effect::Grain {
                    amount: percent("amount"),
                    size: px("size"),
                },
                EffectKind::Vignette => Effect::Vignette {
                    amount: percent("amount"),
                    size: percent("size"),
                    softness: percent("softness"),
                },
                EffectKind::BasicColor => Effect::BasicColor {
                    brightness: percent("brightness"),
                    contrast: percent("contrast"),
                    saturation: percent("saturation"),
                },
                // แปลงไปแล้วด้านบน
                EffectKind::Grade => return None,
                EffectKind::Pixelate => Effect::Pixelate { size: px("size") },
                EffectKind::Posterize => Effect::Posterize {
                    levels: v("levels") as f32,
                },
                EffectKind::Flip => {
                    let axis = e.choice("axis");
                    Effect::Flip {
                        horizontal: axis != 1,
                        vertical: axis != 0,
                    }
                }
                EffectKind::Mirror => Effect::Mirror {
                    position: percent("position"),
                    side: e.choice("side") as u32,
                },
            };
            Some(EffectPass { effect, intensity })
        })
        .collect()
}

/// ค่าของ Color ณ เฟรม `frame` ของคลิป
fn grade_at(e: &ve_core::effect::Effect, frame: Frame) -> Grade {
    let percent = |key: &str| (e.value(key, frame) / 100.0) as f32;
    let wheel = |name: &str| Wheel {
        x: percent(&format!("{name}X")),
        y: percent(&format!("{name}Y")),
        master: percent(&format!("{name}Master")),
    };
    Grade {
        exposure: e.value("exposure", frame) as f32,
        brightness: percent("brightness"),
        contrast: percent("contrast"),
        saturation: percent("saturation"),
        temperature: percent("temperature"),
        tint: percent("tint"),
        highlights: percent("highlights"),
        shadows: percent("shadows"),
        whites: percent("whites"),
        blacks: percent("blacks"),
        lift: wheel("lift"),
        gamma: wheel("gamma"),
        gain: wheel("gain"),
        offset: wheel("offset"),
        balance: color::RANGES
            .map(|r| ["Red", "Green", "Blue"].map(|c| percent(&format!("balance{r}{c}")))),
        vignette: percent("vignetteAmount"),
        vignette_size: percent("vignetteSize"),
        vignette_softness: percent("vignetteSoftness"),
        curves: color::CURVES.map(|c| color::curve_table(c, e.curves.get(c)?)),
    }
}

fn crop_of_layer(project: &Project, clip: &Clip, size: FrameSize, crop: [f64; 4]) -> [f32; 4] {
    if crop == [0.0; 4] {
        return [0.0; 4];
    }
    let (w, h) = (f64::from(size.width()), f64::from(size.height()));
    let video = project
        .find_media(clip.media_id)
        .and_then(|m| m.info.video.as_ref());
    let (cw, ch) = match video {
        Some(v) if v.width > 0 && v.height > 0 => {
            let scale = (w / f64::from(v.width)).min(h / f64::from(v.height));
            (f64::from(v.width) * scale, f64::from(v.height) * scale)
        }
        _ => (w, h),
    };
    let (mx, my) = ((w - cw) / 2.0 / w, (h - ch) / 2.0 / h);
    let (fx, fy) = (cw / w, ch / h);
    [
        (mx + crop[0] / 100.0 * fx) as f32,
        (my + crop[1] / 100.0 * fy) as f32,
        (mx + crop[2] / 100.0 * fx) as f32,
        (my + crop[3] / 100.0 * fy) as f32,
    ]
}
