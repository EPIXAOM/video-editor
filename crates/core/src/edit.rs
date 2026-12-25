//! คำสั่งแก้ Timeline คลิปที่ลิงก์กันถูกแก้พร้อมกันเสมอ

use crate::audio::{self, Filter, FilterId, FilterKind, INPUT_RANGE, PAN_RANGE};
use crate::color::{CurvePoint, curve_ok};
use crate::effect::{self, Effect, EffectId, EffectKind};
use crate::folder::{self, FolderId};
use crate::marker::{self, MarkerId, MarkerPatch};
use crate::media::{MediaId, MediaKind};
use crate::motion::{self, KeyRef, Look, Motion, Placement};
use crate::subtitle::{self, Cue};
use crate::text::{Text, TextMotion, TextPatch};
use crate::timeline::{
    Clip, ClipId, Frame, GAIN_RANGE, NORMAL_SPEED, Track, TrackId, TrackKind, at_normal,
    available_frames, full_volume, volume_range,
};
use crate::transform::{Interpolation, Param, ParamKind, Transform};
use crate::transition::{Transition, TransitionKind, Transitions};
use crate::{EditError, Project, Ticks, arrange, sounds, voice};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ops::RangeInclusive;
use ts_rs::TS;
use uuid::Uuid;

const STILL_SECONDS: i64 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum Edge {
    Start,
    End,
}

/// วิธีวางเมื่อตำแหน่งนั้นมีคลิปอยู่
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum PlaceMode {
    /// วางที่ขอบใกล้สุดของคลิปที่อยู่ตรงนั้น แล้วดันคลิปหลังออก
    #[default]
    Auto,
    /// ตัดคลิปทุก track ที่ตำแหน่งนั้น แล้วดันทุกอย่างที่อยู่หลังออกไปเท่าความยาวที่วาง
    Insert,
    /// ทับช่วงนั้นเฉพาะ track ที่วาง โดยไม่เลื่อนคลิปอื่น
    Overwrite,
}

/// คลิปที่คัดลอกไว้ `offset` นับจากคลิปแรกสุดของชุด
#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct PasteItem {
    #[ts(type = "string")]
    pub track: TrackId,
    #[ts(type = "string")]
    pub media: MediaId,
    /// แทร็กเสียงในไฟล์ของคลิปเสียง
    #[serde(default)]
    #[ts(as = "Option<u32>", optional)]
    pub sound: u32,
    /// มีเมื่อเป็นคลิปข้อความ `media` จะไม่ถูกใช้
    #[serde(default)]
    #[ts(as = "Option<Text>", optional)]
    pub text: Option<Box<Text>>,
    #[ts(type = "number")]
    pub offset: Frame,
    #[ts(type = "number")]
    pub duration: Frame,
    pub source_in: Ticks,
    #[serde(default = "normal_speed")]
    pub speed: u32,
    /// คลิปที่ link เดียวกันในชุดยังลิงก์กันหลังวาง
    #[ts(type = "string | null")]
    pub link: Option<Uuid>,
    /// ค่าภาพของคลิปที่คัดลอกมา
    #[serde(default)]
    #[ts(as = "Option<Transform>", optional)]
    pub transform: Transform,
    /// Effect ของคลิปที่คัดลอกมา
    #[serde(default)]
    #[ts(as = "Option<Vec<Effect>>", optional)]
    pub effects: Vec<Effect>,
    #[serde(default)]
    #[ts(as = "Option<Transitions>", optional)]
    pub transitions: Transitions,
    /// ระดับเสียงของคลิปเสียงที่คัดลอกมา
    #[serde(default = "full_volume")]
    #[ts(as = "Option<Param>", optional)]
    pub volume: Param,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TimelineCommand {
    /// ไฟล์ที่มีเสียงหลายแทร็กได้เสียงครบเท่าที่มี track เสียงว่างรออยู่
    /// วางไฟล์ตามลำดับ เริ่มที่ `at` หรือต่อท้าย Timeline ถ้าไม่ระบุ
    Place {
        #[ts(type = "string[]")]
        media: Vec<MediaId>,
        #[ts(type = "number | null")]
        at: Option<Frame>,
        /// track ปลายทางของส่วนที่ชนิดตรงกัน ส่วนอื่นไปที่ track แรกของชนิดนั้นที่ไม่ล็อก
        #[serde(default)]
        #[ts(optional, type = "string")]
        track: Option<TrackId>,
        #[serde(default)]
        #[ts(optional)]
        mode: Option<PlaceMode>,
    },
    /// เลื่อนหลายคลิปพร้อมกัน ถ้าปลายทางมีคลิปอื่นจะไม่ทำ
    MoveClips {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
        #[ts(type = "number")]
        by: Frame,
    },
    /// ลบแล้วปิดช่วงที่ว่างลงทุก track ช่วงที่ track อื่นยังมีคลิปอยู่จะไม่ถูกปิด ภาพกับเสียงจึงไม่เหลื่อม
    RippleDelete {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
    },
    /// ตัดหรือยืดขอบโดยต้นคลิปอยู่ที่เดิม คลิปที่อยู่หลังเลื่อนตามทุก track
    RippleTrim {
        #[ts(type = "string")]
        clip: ClipId,
        edge: Edge,
        /// สำหรับขอบหน้าคือตำแหน่งที่ต้องการให้เนื้อหาเริ่ม
        #[ts(type = "number")]
        to: Frame,
    },
    /// เปลี่ยนความเร็วโดยต้นคลิปอยู่ที่เดิม ความยาวเปลี่ยนตาม และคลิปที่อยู่หลังเลื่อนตามทุก track
    SetSpeed {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
        /// ร้อยละของความเร็วปกติ
        speed: u32,
    },
    /// ตั้งค่าภาพของคลิปภาพใน `clips` คลิปเสียงในรายการถูกข้าม ค่านอกช่วงถูกจำกัด
    /// ถ้าค่านั้นมี Keyframe จะตั้งหรือเพิ่ม Keyframe ที่ `frame` ซึ่งนับจากต้น Timeline
    SetParam {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
        param: ParamKind,
        value: f64,
        #[ts(type = "number")]
        frame: Frame,
    },
    /// เหมือน `SetParam` แต่หลายค่าพร้อมกัน เช่นตำแหน่งแนวนอนและแนวตั้งเมื่อลากบนจอภาพ
    SetParams {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
        values: Vec<(ParamKind, f64)>,
        #[ts(type = "number")]
        frame: Frame,
    },
    /// เพิ่ม Keyframe ที่ `frame` ด้วยค่าปัจจุบัน หรือลบถ้ามีอยู่แล้ว
    /// ลบตัวสุดท้ายแล้วค่าคงที่ตลอดคลิปเท่ากับค่า ณ เฟรมนั้น
    ToggleKeyframe {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
        param: ParamKind,
        #[ts(type = "number")]
        frame: Frame,
    },
    /// วิธีเปลี่ยนค่าจาก Keyframe ที่ `frame` ไปยังตัวถัดไป
    SetInterpolation {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
        param: ParamKind,
        #[ts(type = "number")]
        frame: Frame,
        interpolation: Interpolation,
    },
    /// เส้นโค้งของ Color จุดว่างคือกลับเป็นเส้นตรง
    SetEffectCurve {
        #[ts(type = "string")]
        clip: ClipId,
        #[ts(type = "string")]
        effect: EffectId,
        curve: String,
        points: Vec<CurvePoint>,
    },
    /// แทน Color ของทุกคลิปด้วยชุดนี้ในตำแหน่งเดิมของ chain เช่นจาก Preset สี Effect อื่นคงเดิม
    ApplyGrade {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
        effects: Vec<Effect>,
    },
    /// กลับเป็นค่าเริ่มต้นและลบ Keyframe ของค่าที่ระบุ หรือทุกค่าถ้าไม่ระบุ
    ResetParams {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
        #[serde(default)]
        #[ts(optional)]
        param: Option<ParamKind>,
    },
    /// เพิ่ม Effect ค่าเริ่มต้นต่อท้ายของทุกคลิปภาพใน `clips`
    AddEffect {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
        kind: EffectKind,
    },
    /// ใส่ Effect และการเคลื่อนไหวชุดหนึ่ง เช่นจาก Preset ต่อท้าย หรือแทนของเดิมทั้งหมด แต่ละคลิปได้ id ใหม่
    ApplyEffects {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
        effects: Vec<Effect>,
        replace: bool,
        #[serde(default)]
        #[ts(optional)]
        motion: Option<Motion>,
        #[serde(default)]
        #[ts(as = "Option<Placement>", optional)]
        placement: Placement,
        /// เคลื่อนไหวรอบตำแหน่ง ขนาด มุม และความทึบที่คลิปมีอยู่ แทนการใช้ค่าตอนสร้าง
        #[serde(default)]
        #[ts(as = "Option<bool>", optional)]
        keep_place: bool,
    },
    /// เลื่อน Keyframe หลายตัวของคลิปพร้อมกัน ไม่ให้หลุดนอกคลิป ตัวอื่นที่อยู่ตรงปลายทางถูกแทน
    MoveKeyframes {
        #[ts(type = "string")]
        clip: ClipId,
        keys: Vec<KeyRef>,
        #[ts(type = "number")]
        by: Frame,
    },
    RemoveKeyframes {
        #[ts(type = "string")]
        clip: ClipId,
        keys: Vec<KeyRef>,
    },
    /// วิธีเปลี่ยนค่าจาก Keyframe เหล่านี้ไปยังตัวถัดไป
    EaseKeyframes {
        #[ts(type = "string")]
        clip: ClipId,
        keys: Vec<KeyRef>,
        interpolation: Interpolation,
    },
    RemoveEffect {
        #[ts(type = "string")]
        clip: ClipId,
        #[ts(type = "string")]
        effect: EffectId,
    },
    /// ย้าย Effect ไปลำดับที่ `to` (0 คือทำก่อนตัวอื่น)
    MoveEffect {
        #[ts(type = "string")]
        clip: ClipId,
        #[ts(type = "string")]
        effect: EffectId,
        to: u32,
    },
    SetEffectEnabled {
        #[ts(type = "string")]
        clip: ClipId,
        #[ts(type = "string")]
        effect: EffectId,
        enabled: bool,
    },
    /// กฎเดียวกับ `SetParam` ค่าที่เป็นตัวเลือกปัดเป็นตัวเลือกที่ใกล้ที่สุด
    SetEffectParam {
        #[ts(type = "string")]
        clip: ClipId,
        #[ts(type = "string")]
        effect: EffectId,
        key: String,
        value: f64,
        #[ts(type = "number")]
        frame: Frame,
    },
    ToggleEffectKeyframe {
        #[ts(type = "string")]
        clip: ClipId,
        #[ts(type = "string")]
        effect: EffectId,
        key: String,
        #[ts(type = "number")]
        frame: Frame,
    },
    SetEffectInterpolation {
        #[ts(type = "string")]
        clip: ClipId,
        #[ts(type = "string")]
        effect: EffectId,
        key: String,
        #[ts(type = "number")]
        frame: Frame,
        interpolation: Interpolation,
    },
    /// กลับเป็นค่าเริ่มต้นและลบ Keyframe ของค่าที่ระบุ หรือทุกค่าถ้าไม่ระบุ เปิดใช้อยู่เหมือนเดิม
    ResetEffect {
        #[ts(type = "string")]
        clip: ClipId,
        #[ts(type = "string")]
        effect: EffectId,
        #[serde(default)]
        #[ts(optional)]
        key: Option<String>,
    },
    /// ใส่หรือเปลี่ยน Transition ที่ขอบของคลิป ความยาวเดิมคงไว้เมื่อเปลี่ยนชนิด
    /// เสียงที่ลิงก์กับคลิปภาพได้ Crossfade หรือ Fade ยาวเท่ากัน แก้เฉพาะเสียงทีหลังได้
    /// ถ้าขอบท้ายมีคลิปติดกันและเป็นชนิดที่ใช้สองคลิป จะเก็บไว้ที่ต้นของคลิปถัดไป
    SetTransition {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
        edge: Edge,
        kind: TransitionKind,
        /// ไม่ระบุคือหนึ่งวินาที หรือความยาวเดิม
        #[serde(default)]
        #[ts(optional, type = "number")]
        duration: Option<Frame>,
    },
    /// ถ้าเป็นคลิปภาพ เสียงที่ลิงก์กันซึ่งมี Transition ที่จุดเดียวกันจะยาวตาม
    SetTransitionDuration {
        #[ts(type = "string")]
        clip: ClipId,
        edge: Edge,
        #[ts(type = "number")]
        duration: Frame,
    },
    SetTransitionParam {
        #[ts(type = "string")]
        clip: ClipId,
        edge: Edge,
        key: String,
        value: f64,
    },
    /// ค่าทั้งหมดกลับเป็นค่าเริ่มต้น ความยาวคงเดิม
    ResetTransition {
        #[ts(type = "string")]
        clip: ClipId,
        edge: Edge,
    },
    /// ถ้าเป็นคลิปภาพ เสียงที่ลิงก์กันกลับไปตัดตรงจุดเดียวกันด้วย
    RemoveTransition {
        #[ts(type = "string")]
        clip: ClipId,
        edge: Edge,
    },
    /// ระดับเสียงของคลิปเสียงใน `clips` เป็น dB คลิปภาพในรายการถูกข้าม กฎเดียวกับ `SetParam`
    SetVolume {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
        value: f64,
        #[ts(type = "number")]
        frame: Frame,
    },
    ToggleVolumeKeyframe {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
        #[ts(type = "number")]
        frame: Frame,
    },
    SetVolumeInterpolation {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
        #[ts(type = "number")]
        frame: Frame,
        interpolation: Interpolation,
    },
    /// กลับเป็น 0 dB และลบ Keyframe
    ResetVolume {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
    },
    /// ค่าของช่องใน Mixer `track` ว่างคือ Master ซึ่งมีแต่ระดับเสียง ค่านอกช่วงถูกจำกัด
    SetMix {
        #[ts(type = "string | null")]
        track: Option<TrackId>,
        #[serde(default)]
        #[ts(optional)]
        gain_db: Option<f32>,
        #[serde(default)]
        #[ts(optional)]
        input_db: Option<f32>,
        #[serde(default)]
        #[ts(optional)]
        pan: Option<f32>,
    },
    /// เพิ่ม Filter ค่าเริ่มต้นต่อท้าย `track` ว่างคือ Master
    AddFilter {
        #[ts(type = "string | null")]
        track: Option<TrackId>,
        kind: FilterKind,
    },
    /// ใส่ Filter ชุดหนึ่ง เช่นจาก Preset ต่อท้าย หรือแทนของเดิมทั้งหมด ได้ id ใหม่ทุกตัว
    ApplyFilters {
        #[ts(type = "string | null")]
        track: Option<TrackId>,
        filters: Vec<Filter>,
        replace: bool,
    },
    RemoveFilter {
        #[ts(type = "string | null")]
        track: Option<TrackId>,
        #[ts(type = "string")]
        filter: FilterId,
    },
    /// ย้าย Filter ไปลำดับที่ `to` (0 คือทำก่อนตัวอื่น)
    MoveFilter {
        #[ts(type = "string | null")]
        track: Option<TrackId>,
        #[ts(type = "string")]
        filter: FilterId,
        to: u32,
    },
    SetFilterEnabled {
        #[ts(type = "string | null")]
        track: Option<TrackId>,
        #[ts(type = "string")]
        filter: FilterId,
        enabled: bool,
    },
    /// ตั้งหลายค่าพร้อมกัน ถ้า `reset` ค่าที่ไม่ได้ระบุกลับเป็นค่าเริ่มต้น เช่นเมื่อใช้ค่าสำเร็จรูป
    SetFilterParams {
        #[ts(type = "string | null")]
        track: Option<TrackId>,
        #[ts(type = "string")]
        filter: FilterId,
        values: Vec<(String, f64)>,
        #[serde(default)]
        #[ts(optional, as = "Option<bool>")]
        reset: bool,
    },
    /// วางข้อความที่ `at` ยาวห้าวินาที บน track ภาพที่ว่างช่วงนั้นและไม่ถูกคลิปอื่นบัง
    /// ถ้าไม่มีจะเพิ่ม track ใหม่ไว้บนสุด `x` และ `y` คือตำแหน่งห่างจากกึ่งกลางภาพ
    AddText {
        text: Box<Text>,
        x: f64,
        y: f64,
        #[ts(type = "number")]
        at: Frame,
    },
    /// วางคำบรรยายหลายบรรทัดด้วยรูปแบบเดียว ถ้าไม่ระบุ `track` ได้ track คำบรรยายใหม่
    AddSubtitles {
        #[serde(default)]
        #[ts(optional, type = "string")]
        track: Option<TrackId>,
        /// รูปแบบ เนื้อหาในนี้ไม่ถูกใช้
        text: Box<Text>,
        x: f64,
        y: f64,
        cues: Vec<Cue>,
    },
    /// ให้ข้อความทุกคลิปใน track เดียวกันมีรูปแบบและตำแหน่งเหมือนคลิปนี้
    ShareTextStyle {
        #[ts(type = "string")]
        clip: ClipId,
    },
    AddMarker {
        marker: MarkerPatch,
    },
    SetMarker {
        #[ts(type = "string")]
        id: MarkerId,
        marker: MarkerPatch,
    },
    RemoveMarkers {
        #[ts(type = "string[]")]
        ids: Vec<MarkerId>,
    },
    AddFolder {
        #[ts(type = "string | null")]
        parent: Option<FolderId>,
        name: String,
    },
    RenameFolder {
        #[ts(type = "string")]
        folder: FolderId,
        name: String,
    },
    PinFolder {
        #[ts(type = "string")]
        folder: FolderId,
        pinned: bool,
    },
    /// นำโฟลเดอร์ออกแต่เก็บของข้างในไว้
    DissolveFolder {
        #[ts(type = "string")]
        folder: FolderId,
    },
    MoveToFolder {
        #[ts(type = "string[]")]
        media: Vec<MediaId>,
        #[ts(type = "string[]")]
        folders: Vec<FolderId>,
        #[ts(type = "string | null")]
        to: Option<FolderId>,
    },
    /// วางเสียงพากย์ที่ `at` โดย `source_in` คือจุดในไฟล์ที่ตรงกับ `at`
    /// ถ้า track ที่เลือกไม่ว่างหรือไม่ระบุ ได้ track ใหม่
    AddVoice {
        #[ts(type = "string")]
        media: MediaId,
        #[serde(default)]
        #[ts(optional, type = "string")]
        track: Option<TrackId>,
        filters: Vec<Filter>,
        #[ts(type = "number")]
        at: Frame,
        source_in: Ticks,
    },
    /// แก้ค่าของคลิปข้อความใน `clips` คลิปอื่นในรายการถูกข้าม
    SetText {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
        patch: Box<TextPatch>,
    },
    /// เปลี่ยนรูปแบบและตำแหน่งทั้งหมดตามแบบสำเร็จรูป เนื้อหาคงเดิม
    ApplyTitle {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
        text: Box<Text>,
        x: f64,
        y: f64,
    },
    Paste {
        items: Vec<PasteItem>,
        #[ts(type = "number")]
        at: Frame,
        insert: bool,
    },
    /// ย้ายไปที่ว่าง หรือแทรกและสลับลำดับถ้าปลายทางมีคลิปอยู่
    Move {
        #[ts(type = "string")]
        clip: ClipId,
        #[ts(type = "number")]
        to: Frame,
        /// ย้ายเฉพาะคลิปนี้ไป track อื่นชนิดเดียวกัน คลิปที่ลิงก์กันอยู่ track เดิม
        #[serde(default)]
        #[ts(optional, type = "string")]
        track: Option<TrackId>,
    },
    /// ถ้าเกินขีดจำกัดจะหยุดที่ขีดจำกัด
    Trim {
        #[ts(type = "string")]
        clip: ClipId,
        edge: Edge,
        #[ts(type = "number")]
        to: Frame,
    },
    /// `clips` ว่างแปลว่าทุกคลิปที่ตำแหน่งนั้น
    Split {
        #[ts(type = "number")]
        at: Frame,
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
    },
    Delete {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
    },
    CloseGaps,
    /// ให้คลิปมีแทร็กเสียงของไฟล์ตามที่เลือกพอดี แทร็กที่เพิ่มได้ track ว่าง ถ้าไม่มีจะเพิ่ม track เสียงใหม่
    SetSounds {
        #[ts(type = "string")]
        clip: ClipId,
        sounds: Vec<u32>,
    },
    /// แยกคลิปที่ระบุออกจากคลิปที่ลิงก์กัน เพื่อย้าย ตัด หรือลบแยกกันได้
    Unlink {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
    },
    /// รวมเสียงที่แยกไว้กลับเข้ากับคลิปภาพของไฟล์เดียวกัน และให้ตรงกับภาพอีกครั้ง
    Link {
        #[ts(type = "string[]")]
        clips: Vec<ClipId>,
    },
    /// track ภาพใหม่อยู่บนสุด track เสียงใหม่อยู่ล่างสุด
    AddTrack {
        kind: TrackKind,
    },
    /// ลบพร้อมคลิปในนั้น คลิปที่เคยลิงก์ไว้ใน track อื่นจะไม่ลิงก์กับอะไรอีก
    RemoveTrack {
        #[ts(type = "string")]
        track: TrackId,
    },
    RenameTrack {
        #[ts(type = "string")]
        track: TrackId,
        name: String,
    },
    /// ค่าที่ไม่ระบุคงเดิม ระดับเสียงถูกจำกัดใน `GAIN_RANGE`
    SetTrack {
        #[ts(type = "string")]
        track: TrackId,
        #[serde(default)]
        #[ts(optional)]
        locked: Option<bool>,
        #[serde(default)]
        #[ts(optional)]
        hidden: Option<bool>,
        #[serde(default)]
        #[ts(optional)]
        muted: Option<bool>,
        #[serde(default)]
        #[ts(optional)]
        solo: Option<bool>,
        #[serde(default)]
        #[ts(optional)]
        gain_db: Option<f32>,
    },
}

pub(crate) fn apply(command: TimelineCommand, project: &mut Project) -> Result<(), EditError> {
    match command {
        TimelineCommand::Place {
            media,
            at,
            track,
            mode: None | Some(PlaceMode::Auto),
        } => place(project, &media, at, track),
        TimelineCommand::Place {
            media,
            at,
            track,
            mode,
        } => {
            let at = at.unwrap_or_else(|| project.end());
            let insert = mode == Some(PlaceMode::Insert);
            let items = place_items(project, &media, track, at, insert)?;
            arrange::paste(project, &items, at, insert)
        }
        TimelineCommand::AddSubtitles {
            track,
            text,
            x,
            y,
            cues,
        } => subtitle::add(project, track, &text, (x, y), cues),
        TimelineCommand::ShareTextStyle { clip } => subtitle::share_style(project, clip),
        TimelineCommand::AddMarker { marker } => marker::add(project, marker),
        TimelineCommand::SetMarker { id, marker } => marker::set(project, id, marker),
        TimelineCommand::RemoveMarkers { ids } => marker::remove(project, &ids),
        TimelineCommand::AddFolder { parent, name } => folder::add(project, parent, &name),
        TimelineCommand::RenameFolder { folder, name } => folder::rename(project, folder, &name),
        TimelineCommand::PinFolder { folder, pinned } => folder::pin(project, folder, pinned),
        TimelineCommand::DissolveFolder { folder } => folder::dissolve(project, folder),
        TimelineCommand::MoveToFolder { media, folders, to } => {
            folder::move_to(project, &media, &folders, to)
        }
        TimelineCommand::AddVoice {
            media,
            track,
            filters,
            at,
            source_in,
        } => voice::add(project, media, track, &filters, at, source_in),
        TimelineCommand::SetSounds { clip, sounds } => sounds::set_sounds(project, clip, &sounds),
        TimelineCommand::Unlink { clips } => sounds::unlink(project, &clips),
        TimelineCommand::Link { clips } => sounds::link(project, &clips),
        TimelineCommand::MoveClips { clips, by } => arrange::move_clips(project, &clips, by),
        TimelineCommand::RippleDelete { clips } => arrange::ripple_delete(project, &clips),
        TimelineCommand::RippleTrim { clip, edge, to } => {
            arrange::ripple_trim(project, clip, edge, to)
        }
        TimelineCommand::SetSpeed { clips, speed } => arrange::set_speed(project, &clips, speed),
        TimelineCommand::SetParam {
            clips,
            param,
            value,
            frame,
        } => change_visuals(project, &clips, |clip| set_value(clip, param, value, frame)),
        TimelineCommand::SetParams {
            clips,
            values,
            frame,
        } => change_visuals(project, &clips, |clip| {
            for &(param, value) in &values {
                set_value(clip, param, value, frame);
            }
        }),
        TimelineCommand::ToggleKeyframe {
            clips,
            param,
            frame,
        } => change_visuals(project, &clips, |clip| {
            let at = frame - clip.start;
            clip.transform.param_mut(param).toggle_at(at);
        }),
        TimelineCommand::SetInterpolation {
            clips,
            param,
            frame,
            interpolation,
        } => {
            if !effect::valid_interpolation(interpolation) {
                return Err(EditError::NoChange);
            }
            change_visuals(project, &clips, |clip| {
                let at = frame - clip.start;
                clip.transform
                    .param_mut(param)
                    .set_interpolation_at(at, interpolation);
            })
        }
        TimelineCommand::ResetParams { clips, param } => change_visuals(project, &clips, |clip| {
            let fresh = Transform::default();
            match param {
                Some(kind) => *clip.transform.param_mut(kind) = fresh.param(kind).clone(),
                None => clip.transform = fresh,
            }
        }),
        TimelineCommand::AddEffect { clips, kind } => {
            change_visuals(project, &clips, |clip| clip.effects.push(Effect::new(kind)))
        }
        TimelineCommand::ApplyEffects {
            clips,
            effects,
            replace,
            motion,
            placement,
            keep_place,
        } => {
            let look = Look {
                effects: &effects,
                motion: motion.as_ref(),
                placement,
                replace,
                keep_place,
            };
            if !look.check() {
                return Err(EditError::NoChange);
            }
            let settings = project.settings.clone();
            change_visuals(project, &clips, |clip| look.put(clip, &settings))
        }
        TimelineCommand::MoveKeyframes { clip, keys, by } => {
            change_visual(project, clip, |c| motion::move_keys(c, &keys, by))
        }
        TimelineCommand::RemoveKeyframes { clip, keys } => {
            change_visual(project, clip, |c| motion::remove_keys(c, &keys))
        }
        TimelineCommand::EaseKeyframes {
            clip,
            keys,
            interpolation,
        } => {
            if !effect::valid_interpolation(interpolation) {
                return Err(EditError::NoChange);
            }
            change_visual(project, clip, |c| {
                motion::ease_keys(c, &keys, interpolation)
            })
        }
        TimelineCommand::ApplyGrade { clips, effects } => {
            let grade = |e: &Effect| e.kind == EffectKind::Grade;
            if !effects.iter().all(|e| grade(e) && e.check()) {
                return Err(EditError::NoChange);
            }
            change_visuals(project, &clips, |clip| {
                let at = clip.effects.iter().position(grade).unwrap_or(0);
                clip.effects.retain(|e| !grade(e));
                let fresh = effects.iter().map(Effect::renewed);
                clip.effects.splice(at..at, fresh);
            })
        }
        TimelineCommand::SetEffectCurve {
            clip,
            effect,
            curve,
            points,
        } => {
            if !points.is_empty() && !curve_ok(&curve, &points) {
                return Err(EditError::UnknownParam(curve));
            }
            change_effect(project, clip, effect, |clip, index| {
                let target = &mut clip.effects[index];
                if target.kind != EffectKind::Grade {
                    return Err(EditError::UnknownParam(curve));
                }
                if points.is_empty() {
                    target.curves.remove(&curve);
                } else {
                    target.curves.insert(curve, points);
                }
                Ok(())
            })
        }
        TimelineCommand::RemoveEffect { clip, effect } => {
            change_effect(project, clip, effect, |clip, index| {
                clip.effects.remove(index);
                Ok(())
            })
        }
        TimelineCommand::MoveEffect { clip, effect, to } => {
            change_effect(project, clip, effect, |clip, index| {
                let moved = clip.effects.remove(index);
                let to = (to as usize).min(clip.effects.len());
                clip.effects.insert(to, moved);
                Ok(())
            })
        }
        TimelineCommand::SetEffectEnabled {
            clip,
            effect,
            enabled,
        } => change_effect(project, clip, effect, |clip, index| {
            clip.effects[index].enabled = enabled;
            Ok(())
        }),
        TimelineCommand::SetEffectParam {
            clip,
            effect,
            key,
            value,
            frame,
        } => change_effect(project, clip, effect, |clip, index| {
            let at = frame - clip.start;
            let (param, spec) = effect_param(&mut clip.effects[index], &key)?;
            effect::set_number(param, &spec, value, at);
            Ok(())
        }),
        TimelineCommand::ToggleEffectKeyframe {
            clip,
            effect,
            key,
            frame,
        } => change_effect(project, clip, effect, |clip, index| {
            let at = frame - clip.start;
            let (param, spec) = effect_param(&mut clip.effects[index], &key)?;
            if spec.is_choice() {
                return Err(EditError::NoChange);
            }
            param.toggle_at(at);
            Ok(())
        }),
        TimelineCommand::SetEffectInterpolation {
            clip,
            effect,
            key,
            frame,
            interpolation,
        } => {
            if !effect::valid_interpolation(interpolation) {
                return Err(EditError::NoChange);
            }
            change_effect(project, clip, effect, |clip, index| {
                let at = frame - clip.start;
                let (param, _) = effect_param(&mut clip.effects[index], &key)?;
                param.set_interpolation_at(at, interpolation);
                Ok(())
            })
        }
        TimelineCommand::ResetEffect { clip, effect, key } => {
            change_effect(project, clip, effect, |clip, index| {
                let target = &mut clip.effects[index];
                let fresh = Effect::new(target.kind);
                match key {
                    Some(key) => {
                        let (param, spec) = effect_param(target, &key)?;
                        *param = crate::transform::Param::new(spec.default);
                    }
                    None => {
                        target.params = fresh.params;
                        target.curves.clear();
                    }
                }
                Ok(())
            })
        }
        TimelineCommand::SetTransition {
            clips,
            edge,
            kind,
            duration,
        } => set_transition(project, &clips, edge, kind, duration),
        TimelineCommand::SetTransitionDuration {
            clip,
            edge,
            duration,
        } => {
            let length = duration.clamp(1, crate::transition::MAX_DURATION);
            let followers = linked_sound(project, clip, edge);
            change_transition(project, clip, edge, |t| {
                t.duration = length;
                Ok(())
            })?;
            each_transition(project, &followers, |slot| {
                if let Some(t) = slot {
                    t.duration = length;
                }
            });
            Ok(())
        }
        TimelineCommand::SetTransitionParam {
            clip,
            edge,
            key,
            value,
        } => change_transition(project, clip, edge, |t| {
            if t.set(&key, value) {
                Ok(())
            } else {
                Err(EditError::UnknownParam(key))
            }
        }),
        TimelineCommand::ResetTransition { clip, edge } => {
            change_transition(project, clip, edge, |t| {
                *t = Transition::new(t.kind, t.duration);
                Ok(())
            })
        }
        TimelineCommand::RemoveTransition { clip, edge } => {
            let exists = |c: &Clip| c.transitions.clone().at_mut(edge).is_some();
            if !project.find_clip(clip).is_some_and(exists) {
                return Err(EditError::UnknownTransition(clip));
            }
            let followers = linked_sound(project, clip, edge);
            change_clips(project, &[clip], None, |c| {
                *c.transitions.at_mut(edge) = None;
            })?;
            each_transition(project, &followers, |slot| *slot = None);
            Ok(())
        }
        TimelineCommand::SetVolume {
            clips,
            value,
            frame,
        } => change_clips(project, &clips, Some(TrackKind::Audio), |clip| {
            if value.is_finite() {
                let range = volume_range();
                let value = value.clamp(*range.start(), *range.end());
                clip.volume.set_at(frame - clip.start, value);
            }
        }),
        TimelineCommand::ToggleVolumeKeyframe { clips, frame } => {
            change_clips(project, &clips, Some(TrackKind::Audio), |clip| {
                clip.volume.toggle_at(frame - clip.start);
            })
        }
        TimelineCommand::SetVolumeInterpolation {
            clips,
            frame,
            interpolation,
        } => {
            if !effect::valid_interpolation(interpolation) {
                return Err(EditError::NoChange);
            }
            change_clips(project, &clips, Some(TrackKind::Audio), |clip| {
                let at = frame - clip.start;
                clip.volume.set_interpolation_at(at, interpolation);
            })
        }
        TimelineCommand::ResetVolume { clips } => {
            change_clips(project, &clips, Some(TrackKind::Audio), |clip| {
                clip.volume = full_volume();
            })
        }
        TimelineCommand::SetMix {
            track,
            gain_db,
            input_db,
            pan,
        } => {
            let set = |value: &mut f32, new: Option<f32>, range: RangeInclusive<f32>| {
                if let Some(new) = new.filter(|v| v.is_finite()) {
                    *value = new.clamp(*range.start(), *range.end());
                }
            };
            match track {
                Some(id) => {
                    let track = sound_track(project, id)?;
                    set(&mut track.gain_db, gain_db, GAIN_RANGE);
                    set(&mut track.input_db, input_db, INPUT_RANGE);
                    set(&mut track.pan, pan, PAN_RANGE);
                }
                None => set(&mut project.master.gain_db, gain_db, GAIN_RANGE),
            }
            Ok(())
        }
        TimelineCommand::AddFilter { track, kind } => {
            let filters = filters_of(project, track)?;
            if filters.len() >= audio::MAX_FILTERS {
                return Err(EditError::TooManyFilters);
            }
            filters.push(Filter::new(kind));
            Ok(())
        }
        TimelineCommand::ApplyFilters {
            track,
            filters: new,
            replace,
        } => {
            if !audio::filters_ok(&new) {
                return Err(EditError::NoChange);
            }
            let filters = filters_of(project, track)?;
            if replace {
                filters.clear();
            }
            if filters.len() + new.len() > audio::MAX_FILTERS {
                return Err(EditError::TooManyFilters);
            }
            filters.extend(new.iter().map(Filter::renewed));
            Ok(())
        }
        TimelineCommand::RemoveFilter { track, filter } => {
            let filters = filters_of(project, track)?;
            let index = filter_index(filters, filter)?;
            filters.remove(index);
            Ok(())
        }
        TimelineCommand::MoveFilter { track, filter, to } => {
            let filters = filters_of(project, track)?;
            let index = filter_index(filters, filter)?;
            let moved = filters.remove(index);
            filters.insert((to as usize).min(filters.len()), moved);
            Ok(())
        }
        TimelineCommand::SetFilterEnabled {
            track,
            filter,
            enabled,
        } => {
            let filters = filters_of(project, track)?;
            let index = filter_index(filters, filter)?;
            filters[index].enabled = enabled;
            Ok(())
        }
        TimelineCommand::SetFilterParams {
            track,
            filter,
            values,
            reset,
        } => {
            let filters = filters_of(project, track)?;
            let index = filter_index(filters, filter)?;
            let target = &mut filters[index];
            if reset {
                target.params = Filter::new(target.kind).params;
            }
            for (key, value) in values {
                if !target.set(&key, value) {
                    return Err(EditError::UnknownParam(key));
                }
            }
            Ok(())
        }
        TimelineCommand::AddText { text, x, y, at } => add_text(project, text, (x, y), at),
        TimelineCommand::SetText { clips, patch } => change_texts(project, &clips, |_, text| {
            text.patch((*patch).clone());
        }),
        TimelineCommand::ApplyTitle { clips, text, x, y } => {
            if !text.check() {
                return Err(EditError::NoChange);
            }
            change_texts(project, &clips, |transform, own| {
                let content = std::mem::take(&mut own.content);
                *own = Text {
                    content,
                    ..(*text).clone()
                };
                place_at(transform, (x, y));
            })
        }
        TimelineCommand::Paste { items, at, insert } => {
            arrange::paste(project, &items, at.max(0), insert)
        }
        TimelineCommand::Move { clip, to, track } => move_clip(project, clip, to, track),
        TimelineCommand::Trim { clip, edge, to } => trim(project, clip, edge, to),
        TimelineCommand::Split { at, clips } => split(project, at, &clips),
        TimelineCommand::Delete { clips } => {
            for id in clips {
                // คลิปที่ลิงก์กันอาจถูกลบไปพร้อมตัวก่อนหน้าแล้ว
                if project.find_clip(id).is_some() {
                    take_group(project, id)?;
                }
            }
            Ok(())
        }
        TimelineCommand::CloseGaps => close_gaps(&mut project.tracks),
        TimelineCommand::AddTrack { kind } => {
            add_track(&mut project.tracks, kind);
            Ok(())
        }
        TimelineCommand::RemoveTrack { track } => remove_track(&mut project.tracks, track),
        TimelineCommand::RenameTrack { track, name } => {
            let name = name.trim();
            if !(1..=40).contains(&name.chars().count()) {
                return Err(EditError::BadName);
            }
            track_mut(&mut project.tracks, track)?.name = name.to_owned();
            Ok(())
        }
        TimelineCommand::SetTrack {
            track,
            locked,
            hidden,
            muted,
            solo,
            gain_db,
        } => {
            let track = track_mut(&mut project.tracks, track)?;
            let set = |value: &mut bool, new: Option<bool>| *value = new.unwrap_or(*value);
            set(&mut track.locked, locked);
            set(&mut track.hidden, hidden);
            set(&mut track.muted, muted);
            set(&mut track.solo, solo);
            if let Some(gain) = gain_db.filter(|g| g.is_finite()) {
                track.gain_db = gain.clamp(*GAIN_RANGE.start(), *GAIN_RANGE.end());
            }
            Ok(())
        }
    }
}

/// track เสียงที่ไม่ล็อก
fn sound_track(project: &mut Project, id: TrackId) -> Result<&mut Track, EditError> {
    let track = track_mut(&mut project.tracks, id)?;
    if track.kind != TrackKind::Audio {
        return Err(EditError::WrongTrack);
    }
    if track.locked {
        return Err(EditError::Locked(id));
    }
    Ok(track)
}

/// Filter ของ track เสียง หรือของ Master ถ้าไม่ระบุ
fn filters_of(
    project: &mut Project,
    track: Option<TrackId>,
) -> Result<&mut Vec<Filter>, EditError> {
    match track {
        Some(id) => Ok(&mut sound_track(project, id)?.filters),
        None => Ok(&mut project.master.filters),
    }
}

fn filter_index(filters: &[Filter], id: FilterId) -> Result<usize, EditError> {
    let index = filters.iter().position(|f| f.id == id);
    index.ok_or(EditError::UnknownFilter(id))
}

fn track_index(tracks: &[Track], id: TrackId) -> Result<usize, EditError> {
    let index = tracks.iter().position(|t| t.id == id);
    index.ok_or(EditError::UnknownTrack(id))
}

fn track_mut(tracks: &mut [Track], id: TrackId) -> Result<&mut Track, EditError> {
    let index = track_index(tracks, id)?;
    Ok(&mut tracks[index])
}

pub(crate) fn place_at(transform: &mut Transform, (x, y): (f64, f64)) {
    for (kind, value) in [(ParamKind::X, x), (ParamKind::Y, y)] {
        let range = kind.range();
        let value = if value.is_finite() { value } else { 0.0 };
        *transform.param_mut(kind) = Param::new(value.clamp(*range.start(), *range.end()));
    }
}

fn add_text(
    project: &mut Project,
    text: Box<Text>,
    place: (f64, f64),
    at: Frame,
) -> Result<(), EditError> {
    if !text.check() {
        return Err(EditError::NoChange);
    }
    let rate = project.settings.frame_rate;
    let start = at.max(0);
    let duration = rate.frames(Ticks(STILL_SECONDS * Ticks::PER_SECOND)).max(1);
    let end = start + duration;
    // ไล่จาก track บนสุดลงมาจนเจอตัวที่มีคลิปในช่วงนั้น ข้อความต้องอยู่เหนือภาพ
    let visual = project.tracks.iter().enumerate().rev();
    let mut chosen = None;
    for (index, track) in visual.filter(|(_, t)| t.kind == TrackKind::Visual) {
        if !track.is_free(start, end) {
            break;
        }
        // ข้อความทั่วไปต้องไม่ปนอยู่ในรายการคำบรรยาย
        if !track.locked && !track.hidden && !track.subtitles {
            chosen = Some(index);
        }
    }
    let index = match chosen {
        Some(index) => index,
        None => add_track(&mut project.tracks, TrackKind::Visual),
    };
    let mut transform = Transform::default();
    place_at(&mut transform, place);
    let track = &mut project.tracks[index];
    track.clips.push(Clip {
        id: Uuid::new_v4(),
        media_id: Uuid::nil(),
        sound: 0,
        text: Some(text),
        start,
        duration,
        source_in: Ticks(0),
        speed: NORMAL_SPEED,
        link: None,
        transform,
        effects: Vec::new(),
        transitions: Transitions::default(),
        volume: full_volume(),
    });
    track.sort();
    Ok(())
}

/// แก้คลิปข้อความใน `ids` คลิปอื่นถูกข้าม
fn change_texts(
    project: &mut Project,
    ids: &[ClipId],
    mut change: impl FnMut(&mut Transform, &mut Text),
) -> Result<(), EditError> {
    let is_text = |id: &ClipId| project.find_clip(*id).is_some_and(|c| c.text.is_some());
    let texts: Vec<ClipId> = ids.iter().copied().filter(is_text).collect();
    if texts.is_empty() {
        return Err(EditError::NotText(ids.first().copied().unwrap_or_default()));
    }
    change_visuals(project, &texts, |clip| {
        if let Some(text) = &mut clip.text {
            change(&mut clip.transform, text);
        }
    })
}

/// ข้อความของคลิปโดยไม่มี Animation ที่ `edge` ใช้กับขอบใหม่ที่เกิดจากการตัด
pub(crate) fn without_motion(clip: &Clip, edge: Edge) -> Option<Box<Text>> {
    let mut text = clip.text.clone()?;
    match edge {
        Edge::Start => text.enter = TextMotion::None,
        Edge::End => text.exit = TextMotion::None,
    }
    Some(text)
}

/// คืนลำดับของ track ใหม่
pub(crate) fn add_track(tracks: &mut Vec<Track>, kind: TrackKind) -> usize {
    let label = match kind {
        TrackKind::Visual => "ภาพ",
        TrackKind::Audio => "เสียง",
    };
    add_named_track(tracks, kind, label)
}

/// ชื่อคือ `label` ตามด้วยเลขที่ยังไม่ซ้ำ คืนลำดับของ track ใหม่
pub(crate) fn add_named_track(tracks: &mut Vec<Track>, kind: TrackKind, label: &str) -> usize {
    let names: HashSet<&str> = tracks.iter().map(|t| t.name.as_str()).collect();
    let name = (1..)
        .map(|n| format!("{label} {n}"))
        .find(|name| !names.contains(name.as_str()))
        .unwrap_or_default();
    let at = tracks.iter().rposition(|t| t.kind == kind);
    let at = at.map_or(tracks.len(), |i| i + 1);
    tracks.insert(at, Track::new(&name, kind));
    at
}

fn remove_track(tracks: &mut Vec<Track>, id: TrackId) -> Result<(), EditError> {
    let index = track_index(tracks, id)?;
    let kind = tracks[index].kind;
    if tracks.iter().filter(|t| t.kind == kind).count() == 1 {
        return Err(EditError::LastTrack);
    }
    if tracks[index].locked {
        return Err(EditError::Locked(id));
    }
    tracks.remove(index);
    sounds::settle_links(tracks);
    Ok(())
}

/// คลิปพร้อมลำดับ track คลิปที่ลิงก์กันมีช่วงเวลาเท่ากันทุกตัว
pub(crate) type Group = Vec<(usize, Clip)>;

pub(crate) fn take_group(project: &mut Project, id: ClipId) -> Result<Group, EditError> {
    let clip = project.find_clip(id).ok_or(EditError::UnknownClip(id))?;
    let link = clip.link;
    let mut group = Vec::new();
    for (index, track) in project.tracks.iter_mut().enumerate() {
        let member = |c: &mut Clip| c.id == id || (link.is_some() && c.link == link);
        group.extend(track.clips.extract_if(.., member).map(|c| (index, c)));
    }
    if let Some((index, _)) = group.iter().find(|(i, _)| project.tracks[*i].locked) {
        return Err(EditError::Locked(project.tracks[*index].id));
    }
    Ok(group)
}

pub(crate) fn put_group(tracks: &mut [Track], group: Group, start: Frame) {
    for (index, mut clip) in group {
        clip.start = start;
        tracks[index].clips.push(clip);
        tracks[index].sort();
    }
}

pub(crate) fn is_free(tracks: &[Track], group: &Group, start: Frame) -> bool {
    group
        .iter()
        .all(|(index, clip)| tracks[*index].is_free(start, start + clip.duration))
}

/// เลื่อนคลิปที่เริ่มตั้งแต่ `from` คลิปใน track ที่ล็อกและคลิปที่ลิงก์กับคลิปเหล่านั้นอยู่กับที่
/// ถ้าทำให้คลิปทับกันจะไม่สำเร็จ
pub(crate) fn locked_error(tracks: &[Track]) -> EditError {
    let locked = tracks.iter().find(|t| t.locked);
    EditError::Locked(locked.map(|t| t.id).unwrap_or_default())
}

pub(crate) fn shift(tracks: &mut [Track], from: Frame, by: Frame) -> Result<(), EditError> {
    let locked = tracks.iter().find(|t| t.locked).map(|t| t.id);
    let Some(locked) = locked else {
        let clips = tracks.iter_mut().flat_map(|t| &mut t.clips);
        clips
            .filter(|c| c.start >= from)
            .for_each(|c| c.start += by);
        return Ok(());
    };
    let pinned: HashSet<Uuid> = tracks
        .iter()
        .filter(|t| t.locked)
        .flat_map(|t| &t.clips)
        .filter_map(|c| c.link)
        .collect();
    for track in tracks.iter_mut().filter(|t| !t.locked) {
        let free = |c: &&mut Clip| c.start >= from && !c.link.is_some_and(|l| pinned.contains(&l));
        track
            .clips
            .iter_mut()
            .filter(free)
            .for_each(|c| c.start += by);
        track.sort();
        let before_zero = track.clips.first().is_some_and(|c| c.start < 0);
        if before_zero || track.clips.windows(2).any(|w| w[0].end() > w[1].start) {
            return Err(EditError::Locked(locked));
        }
    }
    Ok(())
}

fn clips_beside<'a>(tracks: &'a [Track], group: &Group) -> impl Iterator<Item = &'a Clip> {
    let used: Vec<usize> = group.iter().map(|(index, _)| *index).collect();
    let tracks = tracks.iter().enumerate();
    tracks
        .filter(move |(index, _)| used.contains(index))
        .flat_map(|(_, t)| &t.clips)
}

fn middle(clip: &Clip) -> Frame {
    clip.start + clip.duration / 2
}

/// แทรกที่รอยต่อ แล้วดันคลิปหลังออกไปเท่าที่จำเป็น คืนตำแหน่งจริง
fn insert_group(
    tracks: &mut [Track],
    group: Group,
    mut position: Frame,
) -> Result<Frame, EditError> {
    // track อื่นอาจมีคลิปคร่อมรอยต่อที่เลือกไว้
    while let Some(end) = clips_beside(tracks, &group)
        .find(|c| c.start < position && position < c.end())
        .map(Clip::end)
    {
        position = end;
    }
    let duration = group[0].1.duration;
    let next = clips_beside(tracks, &group)
        .map(|c| c.start)
        .filter(|s| *s >= position)
        .min();
    if let Some(next) = next {
        shift(tracks, position, (position + duration - next).max(0))?;
    }
    // คลิปที่ลิงก์กับ track ที่ล็อกไม่ถูกเลื่อน จึงอาจยังขวางอยู่
    if !is_free(tracks, &group, position) {
        return Err(locked_error(tracks));
    }
    put_group(tracks, group, position);
    Ok(position)
}

/// วางที่ `at` ถ้าว่าง ถ้าไม่ว่างให้แทรกที่ขอบใกล้สุดของคลิปที่อยู่ตรงนั้น
fn drop_group(tracks: &mut [Track], group: Group, at: Frame) -> Result<Frame, EditError> {
    let at = at.max(0);
    let under = clips_beside(tracks, &group).find(|c| c.contains(at));
    let position = match under {
        Some(clip) if at < middle(clip) => clip.start,
        Some(clip) => clip.end(),
        None => at,
    };
    insert_group(tracks, group, position)
}

fn place(
    project: &mut Project,
    media: &[MediaId],
    at: Option<Frame>,
    track: Option<TrackId>,
) -> Result<(), EditError> {
    let rate = project.settings.frame_rate;
    let tracks = &project.tracks;
    let chosen = track.map(|id| track_index(tracks, id)).transpose()?;
    let pick = |kind| {
        let wanted = chosen.filter(|i| tracks[*i].kind == kind);
        let open = || tracks.iter().position(|t| t.kind == kind && !t.locked);
        let any = || tracks.iter().position(|t| t.kind == kind);
        wanted.or_else(open).or_else(any)
    };
    let (visual_track, audio_track) = (pick(TrackKind::Visual), pick(TrackKind::Audio));
    let mut at = at.unwrap_or_else(|| project.end());
    for &media_id in media {
        let media = project
            .find_media(media_id)
            .ok_or(EditError::UnknownMedia(media_id))?;
        let duration = match media.info.kind {
            MediaKind::Image => rate.frames(Ticks(STILL_SECONDS * Ticks::PER_SECOND)),
            _ if media.info.duration.is_none() => return Err(EditError::UnknownLength(media_id)),
            _ => available_frames(media, Ticks(0), NORMAL_SPEED, rate),
        }
        .max(1);
        let visual = media.info.video.as_ref().and(visual_track);
        let audio = media.info.audio.as_ref().and(audio_track);
        if let Some(i) = [visual, audio]
            .into_iter()
            .flatten()
            .find(|i| project.tracks[*i].locked)
        {
            return Err(EditError::Locked(project.tracks[i].id));
        }
        let several = media.info.sound_count() > 1;
        let link = (visual.is_some() && audio.is_some() || several).then(Uuid::new_v4);
        let group: Group = [visual, audio]
            .into_iter()
            .flatten()
            .map(|track| {
                let clip = Clip {
                    id: Uuid::new_v4(),
                    media_id,
                    sound: 0,
                    text: None,
                    start: 0,
                    duration,
                    source_in: Ticks(0),
                    speed: NORMAL_SPEED,
                    link,
                    transform: Transform::default(),
                    effects: Vec::new(),
                    transitions: Transitions::default(),
                    volume: full_volume(),
                };
                (track, clip)
            })
            .collect();
        if let Some((_, main)) = group.first().cloned() {
            let start = drop_group(&mut project.tracks, group, at)?;
            if let Some(first) = audio {
                sounds::place_rest(project, &Clip { start, ..main }, first);
            }
            sounds::settle_links(&mut project.tracks);
            at = start + duration;
        }
    }
    Ok(())
}

/// ส่วนภาพและเสียงของแต่ละไฟล์เรียงต่อกัน ตำแหน่งนับจากไฟล์แรก
/// `at` และ `insert` ใช้เลือก track ของเสียงแทร็กที่สองขึ้นไป การวางทับจะไม่ทับเพลงใน track นั้น
fn place_items(
    project: &Project,
    media: &[MediaId],
    track: Option<TrackId>,
    at: Frame,
    insert: bool,
) -> Result<Vec<PasteItem>, EditError> {
    let rate = project.settings.frame_rate;
    let tracks = &project.tracks;
    let chosen = track.map(|id| track_index(tracks, id)).transpose()?;
    let pick = |kind| {
        let wanted = chosen.filter(|i| tracks[*i].kind == kind);
        let open = || tracks.iter().position(|t| t.kind == kind && !t.locked);
        wanted.or_else(open).map(|i| tracks[i].id)
    };
    let mut items = Vec::new();
    let mut offset = 0;
    for &media_id in media {
        let media = project
            .find_media(media_id)
            .ok_or(EditError::UnknownMedia(media_id))?;
        let duration = match media.info.kind {
            MediaKind::Image => rate.frames(Ticks(STILL_SECONDS * Ticks::PER_SECOND)),
            _ if media.info.duration.is_none() => return Err(EditError::UnknownLength(media_id)),
            _ => available_frames(media, Ticks(0), NORMAL_SPEED, rate),
        }
        .max(1);
        let visual = media.info.video.as_ref().map(|_| pick(TrackKind::Visual));
        let audio = media.info.audio.as_ref().map(|_| pick(TrackKind::Audio));
        let parts: Vec<Option<TrackId>> = [visual, audio].into_iter().flatten().collect();
        if parts.contains(&None) {
            let locked = tracks.iter().find(|t| t.locked);
            return Err(EditError::Locked(locked.map(|t| t.id).unwrap_or_default()));
        }
        let mut parts: Vec<(TrackId, u32)> = parts.into_iter().flatten().map(|t| (t, 0)).collect();
        if let Some(Some(first)) = audio {
            let main: Vec<TrackId> = parts.iter().map(|p| p.0).collect();
            let (start, end) = (at + offset, at + offset + duration);
            let under = |t: &Track| -> Vec<Clip> {
                let clips = t.clips.iter().filter(|c| c.overlaps(start, end));
                clips.cloned().collect()
            };
            // คลิปที่ลิงก์กับคลิปซึ่งกำลังถูกทับอยู่แล้ว ถูกทับไปพร้อมกันได้
            let replaced: HashSet<Uuid> = tracks
                .iter()
                .filter(|t| main.contains(&t.id))
                .flat_map(under)
                .filter_map(|c| c.link)
                .collect();
            let open = |t: &&Track| {
                let same = |c: &Clip| c.link.is_some_and(|l| replaced.contains(&l));
                t.kind == TrackKind::Audio && !t.locked && (insert || under(t).iter().all(same))
            };
            let rest = tracks.iter().skip_while(|t| t.id != first).skip(1);
            parts.extend(
                rest.filter(open)
                    .map(|t| t.id)
                    .zip(1..media.info.sound_count()),
            );
        }
        let link = (parts.len() > 1).then(Uuid::new_v4);
        items.extend(parts.into_iter().map(|(track, sound)| PasteItem {
            track,
            media: media_id,
            sound,
            text: None,
            offset,
            duration,
            source_in: Ticks(0),
            speed: NORMAL_SPEED,
            link,
            transform: Transform::default(),
            effects: Vec::new(),
            transitions: Transitions::default(),
            volume: full_volume(),
        }));
        offset += duration;
    }
    Ok(items)
}

fn move_clip(
    project: &mut Project,
    id: ClipId,
    to: Frame,
    track: Option<TrackId>,
) -> Result<(), EditError> {
    let to = to.max(0);
    let mut group = take_group(project, id)?;
    if let Some(target) = track {
        let index = track_index(&project.tracks, target)?;
        let Some(member) = group.iter_mut().find(|(_, c)| c.id == id) else {
            return Err(EditError::UnknownClip(id));
        };
        if project.tracks[member.0].kind != project.tracks[index].kind {
            return Err(EditError::WrongTrack);
        }
        if project.tracks[index].locked {
            return Err(EditError::Locked(target));
        }
        let old = std::mem::replace(&mut member.0, index);
        // เสียงอีกแทร็กของคลิปเดียวกันอยู่ที่นั่น สองแทร็กจึงสลับที่กัน
        let other = group.iter_mut().find(|(i, c)| *i == index && c.id != id);
        if let Some(other) = other {
            other.0 = old;
        }
    }
    let (start, end) = (group[0].1.start, group[0].1.end());
    let tracks = &mut project.tracks;
    if is_free(tracks, &group, to) {
        put_group(tracks, group, to);
        return Ok(());
    }
    // วางทับคลิปอื่นคือการสลับลำดับ ขอบที่ลากเข้าหาต้องเลยกึ่งกลางของคลิปนั้นก่อน
    let to_end = to + (end - start);
    let anchor = if to > start {
        clips_beside(tracks, &group)
            .filter(|c| middle(c) < to_end)
            .max_by_key(|c| c.end())
    } else {
        clips_beside(tracks, &group)
            .filter(|c| middle(c) > to)
            .min_by_key(|c| c.start)
    }
    .map(|c| c.id);
    // ปิดช่องว่างที่ตำแหน่งเดิม ถ้าไม่ทำให้ track อื่นเหลื่อม
    if tracks.iter().all(|t| t.is_free(start, end)) {
        shift(tracks, end, start - end)?;
    }
    let anchor = clips_beside(tracks, &group).find(|c| Some(c.id) == anchor);
    let position = match anchor {
        Some(clip) if to > start => clip.end().max(start),
        Some(clip) => clip.start.min(start),
        None => start,
    };
    insert_group(tracks, group, position)?;
    Ok(())
}

/// ค่าที่ไม่ใช่ตัวเลขถูกข้าม ค่านอกช่วงถูกจำกัด
fn set_value(clip: &mut Clip, param: ParamKind, value: f64, frame: Frame) {
    let range = param.range();
    if !value.is_finite() {
        return;
    }
    let value = value.clamp(*range.start(), *range.end());
    clip.transform
        .param_mut(param)
        .set_at(frame - clip.start, value);
}

pub(crate) fn effect_param<'a>(
    effect: &'a mut Effect,
    key: &str,
) -> Result<(&'a mut crate::transform::Param, effect::ParamSpec), EditError> {
    effect
        .param_mut(key)
        .ok_or_else(|| EditError::UnknownParam(key.to_owned()))
}

/// แก้ Effect หนึ่งตัวของคลิปภาพ `change` ได้คลิปและลำดับของ Effect
///
/// `effect` ที่เป็น nil คือ Color ตัวแรกของคลิป ถ้ายังไม่มีจะสร้างไว้ต้น chain
/// หน้า Color จึงแก้ค่าแรกได้ในขั้นเดียวของ Undo
fn change_effect(
    project: &mut Project,
    clip: ClipId,
    effect: EffectId,
    change: impl FnOnce(&mut Clip, usize) -> Result<(), EditError>,
) -> Result<(), EditError> {
    let effects = &project
        .find_clip(clip)
        .ok_or(EditError::UnknownClip(clip))?
        .effects;
    let index = if effect.is_nil() {
        effects.iter().position(|e| e.kind == EffectKind::Grade)
    } else {
        let found = effects.iter().position(|e| e.id == effect);
        Some(found.ok_or(EditError::UnknownEffect(effect))?)
    };
    change_visual(project, clip, |c| {
        let index = index.unwrap_or_else(|| {
            c.effects.insert(0, Effect::new(EffectKind::Grade));
            0
        });
        change(c, index)
    })
}

/// แก้คลิปภาพคลิปเดียวด้วยการแก้ที่ล้มเหลวได้
fn change_visual(
    project: &mut Project,
    clip: ClipId,
    change: impl FnOnce(&mut Clip) -> Result<(), EditError>,
) -> Result<(), EditError> {
    let mut result = Ok(());
    let mut change = Some(change);
    let outcome = change_visuals(project, &[clip], |c| {
        if let Some(change) = change.take() {
            result = change(c);
        }
    });
    // ข้อผิดพลาดของการแก้บอกสาเหตุได้ชัดกว่า "ไม่มีอะไรเปลี่ยน"
    result?;
    outcome
}

/// ขอบของคลิปเสียงที่ลิงก์กับคลิปภาพซึ่งมี Transition ที่ `edge` คลิปเสียงไม่มีใครตาม
/// จุดตัดที่คร่อมสองคลิปรวมเสียงของคลิปหน้าด้วย เสียงใน track ที่ล็อกถูกข้าม
fn linked_sound(project: &Project, clip: ClipId, edge: Edge) -> Vec<(ClipId, Edge)> {
    let visual = project
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Visual);
    let place = visual
        .flat_map(|t| t.clips.iter().enumerate().map(move |(i, c)| (t, i, c)))
        .find(|(_, _, c)| c.id == clip);
    let Some((track, index, picture)) = place else {
        return Vec::new();
    };
    let previous = track
        .start_transition(index)
        .filter(|_| edge == Edge::Start)
        .and_then(|a| a.from);
    let owners = [(Some(picture), edge), (previous, Edge::End)];
    let owners = owners.into_iter().filter_map(|(c, e)| Some((c?.link?, e)));
    let sound = |link: Uuid| {
        let open = |t: &&Track| t.kind == TrackKind::Audio && !t.locked;
        let clips = project.tracks.iter().filter(open).flat_map(|t| &t.clips);
        clips.filter(move |c| c.link == Some(link)).map(|c| c.id)
    };
    owners
        .flat_map(|(link, e)| sound(link).map(move |id| (id, e)).collect::<Vec<_>>())
        .collect()
}

fn each_transition(
    project: &mut Project,
    places: &[(ClipId, Edge)],
    mut change: impl FnMut(&mut Option<Transition>),
) {
    for clip in project.tracks.iter_mut().flat_map(|t| &mut t.clips) {
        for (_, edge) in places.iter().filter(|(id, _)| *id == clip.id) {
            change(clip.transitions.at_mut(*edge));
        }
    }
}

/// ใส่ให้คลิปที่เลือก แล้วใส่แบบที่คู่กันให้เสียงที่ลิงก์กับคลิปภาพเหล่านั้น
fn set_transition(
    project: &mut Project,
    ids: &[ClipId],
    edge: Edge,
    kind: TransitionKind,
    duration: Option<Frame>,
) -> Result<(), EditError> {
    let mut changed = false;
    for &id in ids {
        match put_transition(project, id, edge, kind, duration) {
            Ok((owner, edge)) => {
                changed = true;
                let clip = project.find_clip(owner);
                let length = clip
                    .and_then(|c| c.transitions.at(edge))
                    .map(|t| t.duration);
                for (sound, edge) in linked_sound(project, owner, edge) {
                    match put_transition(project, sound, edge, kind, length) {
                        Ok(_) | Err(EditError::NoChange | EditError::Locked(_)) => {}
                        Err(e) => return Err(e),
                    }
                }
            }
            // เลือกภาพกับเสียงที่ลิงก์กันไว้ทั้งคู่ เสียงได้ไปพร้อมภาพแล้ว
            Err(EditError::NoChange) => {}
            Err(e) => return Err(e),
        }
    }
    if changed {
        Ok(())
    } else {
        Err(EditError::NoChange)
    }
}

/// คืนคลิปและขอบที่เก็บ Transition ไว้จริง คลิปเสียงได้แบบที่ใช้กับเสียง
fn put_transition(
    project: &mut Project,
    id: ClipId,
    edge: Edge,
    kind: TransitionKind,
    duration: Option<Frame>,
) -> Result<(ClipId, Edge), EditError> {
    let rate = project.settings.frame_rate;
    let second = rate
        .frames(Ticks(Ticks::PER_SECOND + rate.ticks(1).0 / 2))
        .max(1);
    let edge = kind.only().unwrap_or(edge);
    let track = project
        .tracks
        .iter_mut()
        .find(|t| t.clips.iter().any(|c| c.id == id))
        .ok_or(EditError::UnknownClip(id))?;
    if track.locked {
        return Err(EditError::Locked(track.id));
    }
    let kind = match track.kind {
        TrackKind::Visual => kind,
        TrackKind::Audio => kind.for_audio(),
    };
    let clips = &mut track.clips;
    let index = clips.iter().position(|c| c.id == id).unwrap_or_default();
    let touches = |a: usize| clips.get(a + 1).is_some_and(|n| n.start == clips[a].end());
    // จุดตัดหนึ่งจุดมีคลิปท้ายกับคลิปต้น `cut` คือลำดับของคลิปท้าย
    let cut = match edge {
        Edge::Start => index.checked_sub(1).filter(|&i| touches(i)),
        Edge::End => Some(index).filter(|&i| touches(i)),
    };
    let (index, edge) = match cut {
        Some(cut) if kind.crosses() => (cut + 1, Edge::Start),
        _ => (index, edge),
    };
    let before = clips.clone();
    if let Some(cut) = cut {
        // แบบคร่อมจุดตัดแทนที่ของทั้งสองฝั่ง และ Fade Out แทนที่แบบคร่อมจุดตัด
        let crossing = |t: &Option<Transition>| t.as_ref().is_some_and(|t| t.kind.crosses());
        if kind.crosses() {
            clips[cut].transitions.end = None;
        }
        if edge == Edge::End && crossing(&clips[cut + 1].transitions.start) {
            clips[cut + 1].transitions.start = None;
        }
    }
    let slot = clips[index].transitions.at_mut(edge);
    let length = duration.or(slot.as_ref().map(|t| t.duration));
    if slot
        .as_ref()
        .is_none_or(|t| t.kind != kind || duration.is_some())
    {
        *slot = Some(Transition::new(kind, length.unwrap_or(second)));
    }
    if *clips == before {
        return Err(EditError::NoChange);
    }
    Ok((clips[index].id, edge))
}

fn change_transition(
    project: &mut Project,
    clip: ClipId,
    edge: Edge,
    change: impl FnOnce(&mut Transition) -> Result<(), EditError>,
) -> Result<(), EditError> {
    let mut result = Err(EditError::UnknownTransition(clip));
    let mut change = Some(change);
    let outcome = change_clips(project, &[clip], None, |c| {
        if let (Some(t), Some(change)) = (c.transitions.at_mut(edge), change.take()) {
            result = change(t);
        }
    });
    match outcome {
        // บอกสาเหตุที่ชัดกว่า "ไม่มีอะไรเปลี่ยน"
        Err(EditError::NoChange) | Ok(()) => result.and(outcome),
        other => other,
    }
}

/// แก้ค่าภาพของคลิปภาพใน `ids` คลิปเสียงถูกข้าม
fn change_visuals(
    project: &mut Project,
    ids: &[ClipId],
    change: impl FnMut(&mut Clip),
) -> Result<(), EditError> {
    change_clips(project, ids, Some(TrackKind::Visual), change)
}

/// แก้คลิปใน `ids` ถ้าระบุ `only` คลิปชนิดอื่นถูกข้าม
fn change_clips(
    project: &mut Project,
    ids: &[ClipId],
    only: Option<TrackKind>,
    mut change: impl FnMut(&mut Clip),
) -> Result<(), EditError> {
    let mut found = false;
    let mut changed = false;
    for &id in ids {
        let track = project
            .tracks
            .iter_mut()
            .find(|t| t.clips.iter().any(|c| c.id == id))
            .ok_or(EditError::UnknownClip(id))?;
        if only.is_some_and(|kind| track.kind != kind) {
            continue;
        }
        if track.locked {
            return Err(EditError::Locked(track.id));
        }
        found = true;
        if let Some(clip) = track.clips.iter_mut().find(|c| c.id == id) {
            let before = clip.clone();
            change(clip);
            changed |= *clip != before;
        }
    }
    match (found, changed) {
        (false, _) => Err(EditError::WrongTrack),
        (true, false) => Err(EditError::NoChange),
        (true, true) => Ok(()),
    }
}

fn trim(project: &mut Project, id: ClipId, edge: Edge, to: Frame) -> Result<(), EditError> {
    let rate = project.settings.frame_rate;
    let mut group = take_group(project, id)?;
    let clip = group[0].1.clone();
    let source = project.source_of(&clip)?;
    let still = source.is_still();
    let neighbours = || group.iter().flat_map(|(i, _)| &project.tracks[*i].clips);
    let (start, source_in, duration) = match edge {
        Edge::Start => {
            let previous = neighbours().map(Clip::end).filter(|e| *e <= clip.start);
            let earliest_source = if still {
                0
            } else {
                clip.start - rate.frames(at_normal(clip.source_in, clip.speed))
            };
            let earliest = previous.max().unwrap_or(0).max(earliest_source);
            let start = to.max(earliest).min(clip.end() - 1);
            let moved = clip.source_span(start - clip.start, rate).0;
            let source_in = if still { 0 } else { clip.source_in.0 + moved };
            (start, Ticks(source_in.max(0)), clip.end() - start)
        }
        Edge::End => {
            let next = neighbours().map(|c| c.start).filter(|s| *s >= clip.end());
            let available = source.available(clip.source_in, clip.speed, rate);
            let latest = next.min().unwrap_or(Frame::MAX).min(clip.start + available);
            let end = to.min(latest).max(clip.start + 1);
            (clip.start, clip.source_in, end - clip.start)
        }
    };
    for (_, member) in &mut group {
        member.source_in = source_in;
        member.duration = duration;
        member.shift_keyframes(start - clip.start);
    }
    put_group(&mut project.tracks, group, start);
    Ok(())
}

pub(crate) fn split(project: &mut Project, at: Frame, only: &[ClipId]) -> Result<(), EditError> {
    let rate = project.settings.frame_rate;
    let clips = project.tracks.iter().flat_map(|t| &t.clips);
    let locked: HashSet<ClipId> = project
        .tracks
        .iter()
        .filter(|t| t.locked)
        .flat_map(|t| &t.clips)
        .map(|c| c.id)
        .collect();
    let targets: Vec<ClipId> = clips
        .filter(|c| c.start < at && at < c.end())
        .filter(|c| !only.is_empty() || !locked.contains(&c.id))
        .filter(|c| only.is_empty() || only.contains(&c.id))
        .map(|c| c.id)
        .collect();
    for id in targets {
        // อาจถูกตัดไปแล้วพร้อมคลิปที่ลิงก์กัน
        if !project.find_clip(id).is_some_and(|c| c.end() > at) {
            continue;
        }
        let mut left = take_group(project, id)?;
        let first = &left[0].1;
        let kept = at - first.start;
        let skipped = first.source_span(kept, rate);
        let start = first.start;
        let still = project.source_of(first).is_ok_and(|s| s.is_still());
        let link = first.link.map(|_| Uuid::new_v4());
        let mut right = left.clone();
        for (_, clip) in &mut right {
            clip.id = Uuid::new_v4();
            clip.link = link;
            clip.duration -= kept;
            clip.shift_keyframes(kept);
            clip.transitions.start = None;
            clip.text = without_motion(clip, Edge::Start);
            if !still {
                clip.source_in.0 += skipped.0;
            }
        }
        for (_, clip) in &mut left {
            clip.duration = kept;
            clip.transitions.end = None;
            clip.text = without_motion(clip, Edge::End);
        }
        put_group(&mut project.tracks, left, start);
        put_group(&mut project.tracks, right, at);
    }
    Ok(())
}

/// ปิดช่วงที่ว่างพร้อมกันทุก track เพื่อไม่ให้ภาพและเสียงเหลื่อม
/// ช่วงที่ปิดไม่ได้เพราะคลิปใน track ที่ล็อกจะถูกข้ามไป
fn close_gaps(tracks: &mut [Track]) -> Result<(), EditError> {
    let mut position = 0;
    loop {
        let clips = |tracks: &[Track]| {
            tracks
                .iter()
                .flat_map(|t| &t.clips)
                .cloned()
                .collect::<Vec<_>>()
        };
        let all = clips(tracks);
        if let Some(end) = all
            .iter()
            .filter(|c| c.contains(position))
            .map(Clip::end)
            .max()
        {
            position = end;
            continue;
        }
        let Some(next) = all.iter().map(|c| c.start).filter(|s| *s > position).min() else {
            return Ok(());
        };
        let mut moved = tracks.to_vec();
        if shift(&mut moved, next, position - next).is_ok() {
            tracks.clone_from_slice(&moved);
        }
        if !clips(tracks).iter().any(|c| c.contains(position)) {
            position = next;
        }
    }
}

fn normal_speed() -> u32 {
    NORMAL_SPEED
}
