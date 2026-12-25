//! แปลงค่าที่ผู้ใช้เลือกเป็นแผนที่ทำได้จริง
//!
//! ไล่จากค่าที่สำคัญกว่าไปหาค่าที่ขึ้นกับมัน: รูปแบบไฟล์ → Codec → ขนาด → ตัวเข้ารหัส → ที่เหลือ
//! ตัวเลือกที่ขัดกับค่าก่อนหน้าถูกปิดพร้อมเหตุผล ถ้าผู้ใช้เลือกตัวที่ถูกปิดอยู่ จะเปลี่ยนให้และบอกเสมอ
//! หน้าจอและตัวส่งออกใช้กฎชุดเดียวกันนี้

use crate::settings::{audio_bitrate, video_bitrate};
use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use ve_core::Settings;
use ve_core::export::{
    AudioCodec, Codec, Container, Effort, EncoderBackend, ExportOptions, Profile, Quality,
    SAMPLE_RATES,
};
use ve_core::media::FrameRate;
use ve_media::encoders::EncoderStatus;

const SHORT_SIDES: [u32; 7] = [4320, 2160, 1440, 1080, 720, 480, 360];
const RATES: [(u32, u32); 8] = [
    (24_000, 1001),
    (24, 1),
    (25, 1),
    (30_000, 1001),
    (30, 1),
    (50, 1),
    (60_000, 1001),
    (60, 1),
];
const KEYFRAMES_MS: [u32; 6] = [500, 1000, 2000, 3000, 5000, 10_000];
const AUDIO_KBPS: [u32; 6] = [96, 128, 192, 256, 320, 384];
const MP3_KBPS: u32 = 320;
const MP3_RATE: u32 = 48_000;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, rename = "ExportChoice")]
pub struct Choice {
    /// ค่าที่ใส่ใน `ExportOptions` ได้ทันที
    #[ts(type = "unknown")]
    pub value: Value,
    pub label: String,
    /// เหตุผลที่เลือกไม่ได้ตอนนี้
    pub blocked: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, rename = "ExportField")]
pub struct Field {
    /// ชื่อช่องใน `ExportOptions`
    pub key: &'static str,
    pub label: &'static str,
    pub selected: usize,
    pub choices: Vec<Choice>,
    /// เหตุผลที่ค่านี้ไม่มีผลเลยกับค่าอื่นที่เลือกไว้
    pub blocked: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, rename = "ExportPlan")]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub options: ExportOptions,
    /// ไฟล์เสียงอย่างเดียว ไม่ใช้ตัวเข้ารหัสภาพ
    pub sound_only: bool,
    /// None ถ้ายังตรวจเครื่องไม่เสร็จหรือไม่มีตัวที่ใช้ได้
    pub encoder: Option<String>,
    pub width: u32,
    pub height: u32,
    pub frame_rate: FrameRate,
    #[ts(type = "number")]
    pub frames: i64,
    /// บิตต่อวินาทีของภาพ
    #[ts(type = "number")]
    pub bitrate: u64,
    #[ts(type = "number")]
    pub bytes: u64,
    pub fields: Vec<Field>,
    /// ค่าที่โปรแกรมเปลี่ยนให้ พร้อมเหตุผล
    pub adjusted: Vec<String>,
    /// ใช้ได้ แต่ผู้ใช้ควรรู้
    pub warnings: Vec<String>,
}

pub fn codec_name(codec: Codec) -> &'static str {
    match codec {
        Codec::H264 => "H.264",
        Codec::H265 => "H.265",
        Codec::Av1 => "AV1",
    }
}

fn container_name(container: Container) -> &'static str {
    match container {
        Container::Mp4 => "MP4",
        Container::Mov => "MOV",
        Container::Mkv => "MKV",
        Container::Mp3 => "MP3",
        Container::M4a => "M4A",
        Container::Wav => "WAV",
        Container::Flac => "FLAC",
    }
}

fn backend_name(backend: EncoderBackend) -> &'static str {
    match backend {
        EncoderBackend::Nvenc => "การ์ดจอ NVIDIA",
        EncoderBackend::Amf => "การ์ดจอ AMD",
        EncoderBackend::QuickSync => "การ์ดจอ Intel",
        EncoderBackend::Software => "CPU",
    }
}

fn audio_name(codec: AudioCodec) -> &'static str {
    match codec {
        AudioCodec::Aac => "AAC",
        AudioCodec::Opus => "Opus",
        AudioCodec::Flac => "FLAC",
        AudioCodec::Pcm => "PCM",
        AudioCodec::Mp3 => "MP3",
    }
}

fn rate_name(rate: FrameRate) -> String {
    let fps = f64::from(rate.num) / f64::from(rate.den);
    let text = format!("{fps:.3}");
    format!("{} fps", text.trim_end_matches('0').trim_end_matches('.'))
}

fn kilohertz(rate: u32) -> String {
    format!("{} kHz", f64::from(rate) / 1000.0)
}

/// ขนาดภาพที่มีด้านสั้นตามที่ขอ ในสัดส่วนของโปรเจกต์
pub fn output_size(project: &Settings, short_side: Option<u32>) -> (u32, u32) {
    let short = project.width.min(project.height);
    let Some(side) = short_side.filter(|s| *s != short) else {
        return (project.width, project.height);
    };
    let scale = |v: u32| {
        let exact = f64::from(v) * f64::from(side) / f64::from(short);
        (exact / 2.0).round() as u32 * 2
    };
    (scale(project.width), scale(project.height))
}

/// เวลาของเฟรมสุดท้ายต้องไม่หาย จำนวนเฟรมจึงปัดขึ้น
pub fn output_frames(project: FrameRate, output: FrameRate, frames: i64) -> i64 {
    let up = i128::from(frames) * i128::from(project.den) * i128::from(output.num);
    let down = i128::from(project.num) * i128::from(output.den);
    ((up + down - 1) / down) as i64
}

/// เฟรมของโปรเจกต์ที่กำลังแสดงเมื่อเฟรมที่ `frame` ของไฟล์เริ่ม
pub fn source_frame(project: FrameRate, output: FrameRate, frame: i64) -> i64 {
    let up = i128::from(frame) * i128::from(output.den) * i128::from(project.num);
    let down = i128::from(output.num) * i128::from(project.den);
    (up / down) as i64
}

fn codec_block(container: Container, codec: Codec) -> Option<String> {
    (container == Container::Mov && codec == Codec::Av1).then(|| "MOV ไม่รองรับ AV1".into())
}

fn size_block(codec: Codec, (width, height): (u32, u32)) -> Option<String> {
    if width.max(height) > 8192 {
        return Some("ด้านยาวเกิน 8192 พิกเซล".into());
    }
    if width.min(height) < 64 {
        return Some("ภาพเล็กเกินไป".into());
    }
    let too_big = width.max(height) > 4096 || width * height > 4096 * 2304;
    (codec == Codec::H264 && too_big).then(|| "ใหญ่เกินที่ H.264 รองรับ ใช้ H.265 หรือ AV1".into())
}

fn encoder_block(
    all: &[EncoderStatus],
    backend: EncoderBackend,
    codec: Codec,
    (width, height): (u32, u32),
) -> Option<String> {
    let found = all
        .iter()
        .find(|e| e.backend == backend && e.codec == codec && e.usable);
    if found.is_none() {
        let works = all.iter().any(|e| e.backend == backend && e.usable);
        let name = backend_name(backend);
        return Some(if works {
            format!("{name}ในเครื่องนี้ไม่รองรับ {}", codec_name(codec))
        } else {
            format!("ไม่พบ{name}ที่ใช้ได้ในเครื่องนี้")
        });
    }
    // AV1 ของ AMD เติมขอบให้หารลงตัวแล้วไม่บอกในไฟล์ เช่น 1080 กลายเป็น 1082
    let padded = !width.is_multiple_of(64) || !height.is_multiple_of(16);
    (backend == EncoderBackend::Amf && codec == Codec::Av1 && padded)
        .then(|| format!("AV1 ของการ์ดจอ AMD ทำขนาด {width}×{height} ไม่ตรง"))
}

fn ten_bit_block(codec: Codec, backend: Option<EncoderBackend>) -> Option<String> {
    match (codec, backend) {
        (Codec::H264, _) => Some("เครื่องเล่นส่วนใหญ่ไม่เล่น H.264 แบบ 10-bit".into()),
        (Codec::H265, Some(EncoderBackend::Software)) => {
            Some("H.265 ด้วย CPU ทำได้เฉพาะ 8-bit".into())
        }
        _ => None,
    }
}

fn profile_block(codec: Codec, ten_bit: bool, profile: Profile) -> Option<String> {
    let reason = match (profile, codec) {
        (Profile::High, Codec::H265) => "มีเฉพาะใน H.264",
        (Profile::Main10, Codec::H264) => "มีเฉพาะใน H.265",
        (Profile::Main, Codec::H265) if ten_bit => "Main ใช้กับ 8-bit เท่านั้น",
        (Profile::Main10, Codec::H265) if !ten_bit => "Main 10 ใช้กับ 10-bit เท่านั้น",
        _ => return None,
    };
    Some(reason.into())
}

fn audio_block(container: Container, codec: AudioCodec) -> Option<String> {
    let name = audio_name(codec);
    match (container, codec) {
        (_, AudioCodec::Mp3) => Some("ใช้กับไฟล์ MP3 เท่านั้น".into()),
        (_, AudioCodec::Aac) | (Container::Mkv, _) | (Container::Mov, AudioCodec::Pcm) => None,
        (Container::Mp4, _) => Some(format!("เครื่องเล่นหลายตัวไม่เล่น {name} ใน MP4")),
        (_, _) => Some(format!("{} ไม่รองรับ {name}", container_name(container))),
    }
}

/// รายการของค่าหนึ่งช่องระหว่างสร้าง
struct List<T> {
    key: &'static str,
    label: &'static str,
    items: Vec<(T, String, Option<String>)>,
}

impl<T: Clone + PartialEq + Serialize> List<T> {
    fn new(key: &'static str, label: &'static str) -> Self {
        Self {
            key,
            label,
            items: Vec::new(),
        }
    }

    fn add(&mut self, value: T, label: impl Into<String>, blocked: Option<String>) {
        self.items.push((value, label.into(), blocked));
    }
}

struct Builder {
    fields: Vec<Field>,
    adjusted: Vec<String>,
}

impl Builder {
    /// เลือกค่าที่ขอ หรือตัวแรกที่ใช้ได้ถ้าค่าที่ขอถูกปิด
    fn pick<T: Clone + PartialEq + Serialize>(&mut self, list: List<T>, wanted: &mut T) {
        let List { key, label, items } = list;
        let mut selected = items.iter().position(|(v, ..)| v == wanted).unwrap_or(0);
        if let Some((_, old, Some(why))) = items.get(selected)
            && let Some(free) = items.iter().position(|(.., blocked)| blocked.is_none())
        {
            let new = &items[free].1;
            self.adjusted
                .push(format!("{label}: ใช้ {new} แทน {old} เพราะ{why}"));
            selected = free;
            *wanted = items[free].0.clone();
        }
        let choices = items.into_iter().map(|(value, label, blocked)| Choice {
            value: json!(value),
            label,
            blocked,
        });
        self.fields.push(Field {
            key,
            label,
            selected,
            choices: choices.collect(),
            blocked: None,
        });
    }

    /// ปิดทั้งช่องที่เพิ่งเพิ่ม
    fn block(&mut self, reason: Option<String>) {
        if let Some(field) = self.fields.last_mut() {
            field.blocked = reason;
        }
    }
}

/// Bitrate และ Sample rate ของเสียง ใช้ร่วมกันทั้งไฟล์วิดีโอและไฟล์เสียง
fn pick_sound_quality(b: &mut Builder, project: &Settings, o: &mut ExportOptions) {
    let mp3 = o.audio_codec == AudioCodec::Mp3;
    if mp3 && o.audio_kbps > MP3_KBPS {
        b.adjusted.push(format!(
            "Bitrate เสียง: ใช้ {MP3_KBPS} kbps แทน {} kbps เพราะเป็นค่าสูงสุดของ MP3",
            o.audio_kbps
        ));
        o.audio_kbps = MP3_KBPS;
    }
    let mut list = List::new("audioKbps", "Bitrate เสียง");
    let mut kbps = AUDIO_KBPS.to_vec();
    kbps.retain(|k| !mp3 || *k <= MP3_KBPS);
    kbps.push(o.audio_kbps);
    kbps.sort_unstable();
    kbps.dedup();
    for k in kbps {
        list.add(k, format!("{k} kbps"), None);
    }
    b.pick(list, &mut o.audio_kbps);
    let name = audio_name(o.audio_codec);
    b.block(
        o.audio_codec
            .lossless()
            .then(|| format!("{name} เก็บเสียงครบ จึงไม่มี Bitrate ให้ตั้ง")),
    );

    let mut list = List::new("sampleRate", "Sample rate");
    let codec = o.audio_codec;
    let block = |rate: u32| match codec {
        AudioCodec::Opus if rate != 48_000 => Some("Opus ใช้ 48 kHz เท่านั้น".to_owned()),
        AudioCodec::Mp3 if rate > MP3_RATE => Some("MP3 ได้ไม่เกิน 48 kHz".to_owned()),
        _ => None,
    };
    let own = o.sample_rate.filter(|r| *r == project.sample_rate);
    let label = format!("{} (เท่าโปรเจกต์)", kilohertz(project.sample_rate));
    list.add(own, label, block(project.sample_rate));
    for rate in SAMPLE_RATES {
        if rate != project.sample_rate {
            list.add(Some(rate), kilohertz(rate), block(rate));
        }
    }
    b.pick(list, &mut o.sample_rate);
}

/// ไฟล์เสียงอย่างเดียว ค่าของภาพคงไว้เผื่อผู้ใช้กลับไปส่งออกวิดีโอ
fn sound_plan(project: &Settings, frames: i64, mut o: ExportOptions, mut b: Builder) -> Plan {
    if let Some(codec) = o.container.sound_codec() {
        // ไฟล์กำหนด Codec อยู่แล้ว จึงไม่ใช่ค่าที่ต้องบอกว่าเปลี่ยนให้
        o.audio_codec = codec;
    }
    pick_sound_quality(&mut b, project, &mut o);
    let rate = o.sample_rate.unwrap_or(project.sample_rate);
    let seconds = project.frame_rate.ticks(frames).as_seconds();
    Plan {
        sound_only: true,
        encoder: None,
        width: project.width,
        height: project.height,
        frame_rate: project.frame_rate,
        frames,
        bitrate: 0,
        bytes: (audio_bitrate(&o, rate) as f64 * seconds / 8.0) as u64,
        fields: b.fields,
        adjusted: b.adjusted,
        warnings: Vec::new(),
        options: o,
    }
}

/// `encoders` เป็น None ระหว่างที่ยังตรวจเครื่องไม่เสร็จ
#[allow(clippy::too_many_lines)]
pub fn plan(
    project: &Settings,
    frames: i64,
    mut o: ExportOptions,
    encoders: Option<&[EncoderStatus]>,
) -> Plan {
    let mut b = Builder {
        fields: Vec::new(),
        adjusted: Vec::new(),
    };

    let mut list = List::new("container", "ไฟล์");
    for c in Container::all() {
        let about = match c {
            Container::Mp4 => "เปิดได้แทบทุกเครื่อง",
            Container::Mov => "สำหรับโปรแกรมของ Apple",
            Container::Mkv => "รับเสียงได้ทุกแบบ",
            Container::Mp3 => "เฉพาะเสียง เปิดได้ทุกเครื่อง",
            Container::M4a => "เฉพาะเสียง ไฟล์เล็ก",
            Container::Wav => "เฉพาะเสียง ไม่บีบอัด",
            Container::Flac => "เฉพาะเสียง ไม่เสียคุณภาพ",
        };
        list.add(c, format!("{} {about}", container_name(c)), None);
    }
    b.pick(list, &mut o.container);
    if o.container.is_sound() {
        return sound_plan(project, frames, o, b);
    }

    let mut list = List::new("codec", "Codec ภาพ");
    for c in [Codec::H264, Codec::H265, Codec::Av1] {
        let about = match c {
            Codec::H264 => "เปิดได้แทบทุกเครื่อง",
            Codec::H265 => "ไฟล์เล็กกว่า",
            Codec::Av1 => "ไฟล์เล็กที่สุด",
        };
        let label = format!("{} {about}", codec_name(c));
        list.add(c, label, codec_block(o.container, c));
    }
    b.pick(list, &mut o.codec);

    let short = project.width.min(project.height);
    let mut list = List::new("shortSide", "ขนาดภาพ");
    let project_size = (project.width, project.height);
    // Preset ที่ขอขนาดเดียวกับโปรเจกต์ยังเก็บค่าเดิมไว้ เผื่อใช้กับโปรเจกต์อื่น
    let own = o.short_side.filter(|s| *s == short);
    list.add(
        own,
        format!("{}×{} (เท่าโปรเจกต์)", project.width, project.height),
        size_block(o.codec, project_size),
    );
    let mut sides: Vec<u32> = SHORT_SIDES.to_vec();
    sides.extend(o.short_side);
    sides.sort_unstable_by(|a, b| b.cmp(a));
    sides.dedup();
    for side in sides.into_iter().filter(|s| *s != short) {
        let size = output_size(project, Some(side));
        let blocked = size_block(o.codec, size);
        list.add(Some(side), format!("{}×{}", size.0, size.1), blocked);
    }
    b.pick(list, &mut o.short_side);
    let (width, height) = output_size(project, o.short_side);

    let mut list = List::new("frameRate", "Frame rate");
    let own = o.frame_rate.filter(|r| *r == project.frame_rate);
    let label = format!("{} (เท่าโปรเจกต์)", rate_name(project.frame_rate));
    list.add(own, label, None);
    let mut rates: Vec<_> = RATES.map(|(num, den)| FrameRate { num, den }).to_vec();
    if let Some(rate) = o.frame_rate.filter(|r| !rates.contains(r)) {
        rates.push(rate);
    }
    for rate in rates.into_iter().filter(|r| *r != project.frame_rate) {
        list.add(Some(rate), rate_name(rate), None);
    }
    b.pick(list, &mut o.frame_rate);
    let frame_rate = o.frame_rate.unwrap_or(project.frame_rate);

    // ตัวเข้ารหัส
    let backends = [
        EncoderBackend::Nvenc,
        EncoderBackend::Amf,
        EncoderBackend::QuickSync,
        EncoderBackend::Software,
    ];
    let blocked =
        |backend| encoders.and_then(|all| encoder_block(all, backend, o.codec, (width, height)));
    let automatic = encoders.and_then(|_| backends.into_iter().find(|b| blocked(*b).is_none()));
    let mut list = List::new("backend", "เข้ารหัสด้วย");
    let label = match (encoders, automatic) {
        (None, _) => "กำลังตรวจเครื่อง".into(),
        (Some(_), Some(found)) => format!("อัตโนมัติ ({})", backend_name(found)),
        (Some(_), None) => "ไม่มีตัวที่ใช้ได้ในเครื่องนี้".into(),
    };
    list.add(None, label, None);
    for backend in backends {
        let note = match backend {
            EncoderBackend::QuickSync => " (ผู้พัฒนายังไม่ได้ทดสอบกับเครื่องจริง)",
            EncoderBackend::Software => " (ช้ากว่า)",
            _ => "",
        };
        let label = format!("{}{note}", backend_name(backend));
        list.add(Some(backend), label, blocked(backend));
    }
    b.pick(list, &mut o.backend);
    let backend = o.backend.or(automatic);
    let encoder = encoders.and_then(|all| {
        let found = all
            .iter()
            .find(|e| Some(e.backend) == backend && e.codec == o.codec && e.usable);
        found.map(|e| e.name.to_owned())
    });

    let mut list = List::new("quality", "คุณภาพ");
    for (quality, label) in [
        (Quality::High, "สูง"),
        (Quality::Medium, "ปานกลาง"),
        (Quality::Small, "ไฟล์เล็ก"),
        (Quality::Custom, "กำหนด Bitrate เอง"),
    ] {
        list.add(quality, label, None);
    }
    b.pick(list, &mut o.quality);

    let mut list = List::new("effort", "ความละเอียดในการเข้ารหัส");
    for (effort, label) in [
        (Effort::Fast, "เร็ว"),
        (Effort::Balanced, "สมดุล"),
        (Effort::Best, "ละเอียด (ช้ากว่า)"),
    ] {
        list.add(effort, label, None);
    }
    b.pick(list, &mut o.effort);
    b.block(
        (backend == Some(EncoderBackend::Software) && o.codec == Codec::H264)
            .then(|| "H.264 ด้วย CPU มีระดับเดียว".into()),
    );

    let mut list = List::new("tenBit", "Pixel format");
    list.add(false, "8-bit 4:2:0", None);
    list.add(true, "10-bit 4:2:0", ten_bit_block(o.codec, backend));
    b.pick(list, &mut o.ten_bit);

    let mut list = List::new("profile", "Profile");
    for (profile, label) in [
        (Profile::Auto, "อัตโนมัติ"),
        (Profile::Main, "Main"),
        (Profile::High, "High"),
        (Profile::Main10, "Main 10"),
    ] {
        list.add(profile, label, profile_block(o.codec, o.ten_bit, profile));
    }
    b.pick(list, &mut o.profile);
    b.block((o.codec == Codec::Av1).then(|| "AV1 ใช้ Main เสมอ".into()));

    let mut list = List::new("keyframeMs", "ระยะ Keyframe");
    let mut every = KEYFRAMES_MS.to_vec();
    every.push(o.keyframe_ms);
    every.sort_unstable();
    every.dedup();
    for ms in every {
        let label = format!("ทุก {} วินาที", f64::from(ms) / 1000.0);
        list.add(ms, label, None);
    }
    b.pick(list, &mut o.keyframe_ms);

    let mut list = List::new("audioCodec", "Codec เสียง");
    for c in [
        AudioCodec::Aac,
        AudioCodec::Opus,
        AudioCodec::Flac,
        AudioCodec::Pcm,
    ] {
        let label = match c {
            AudioCodec::Flac => "FLAC ไม่เสียคุณภาพ",
            AudioCodec::Pcm => "PCM 24-bit ไม่บีบอัด",
            _ => audio_name(c),
        };
        list.add(c, label, audio_block(o.container, c));
    }
    b.pick(list, &mut o.audio_codec);

    pick_sound_quality(&mut b, project, &mut o);

    let mut warnings = Vec::new();
    if o.codec != Codec::H264 {
        let name = codec_name(o.codec);
        warnings.push(format!("เครื่องเก่าหรือโปรแกรมเก่าอาจเปิด {name} ไม่ได้"));
    }
    if width > project.width {
        warnings.push("ภาพใหญ่กว่าโปรเจกต์ วิดีโอจะถูกขยายและไม่คมขึ้น".into());
    }
    let fps = |r: FrameRate| f64::from(r.num) / f64::from(r.den);
    if fps(frame_rate) > fps(project.frame_rate) {
        warnings.push("Frame rate สูงกว่าโปรเจกต์ บางเฟรมจะซ้ำ ภาพไม่ลื่นขึ้น".into());
    } else if fps(frame_rate) < fps(project.frame_rate) {
        warnings.push("Frame rate ต่ำกว่าโปรเจกต์ บางเฟรมจะถูกข้าม".into());
    }
    if o.ten_bit {
        warnings
            .push("โปรแกรมประมวลผลออกมาเป็น 8-bit การเลือก 10-bit ช่วยลดแถบสีจากการบีบอัดเท่านั้น".into());
    }

    let bitrate = video_bitrate(&o, (width, height), frame_rate);
    let sound = audio_bitrate(&o, o.sample_rate.unwrap_or(project.sample_rate));
    let seconds = project.frame_rate.ticks(frames).as_seconds();
    Plan {
        sound_only: false,
        encoder,
        width,
        height,
        frame_rate,
        frames: output_frames(project.frame_rate, frame_rate, frames),
        bitrate,
        bytes: ((bitrate + sound) as f64 * seconds / 8.0) as u64,
        fields: b.fields,
        adjusted: b.adjusted,
        warnings,
        options: o,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use ve_core::export::builtin_presets;
    use ve_media::encoders;

    const PROJECT: Settings = Settings {
        width: 1920,
        height: 1080,
        frame_rate: FrameRate { num: 30, den: 1 },
        sample_rate: 48_000,
    };

    fn machine(usable: &[&str]) -> Vec<EncoderStatus> {
        let all = encoders::names().map(|name| {
            let (codec, backend) = encoders::find(name).unwrap();
            EncoderStatus {
                name,
                codec,
                backend,
                usable: usable.contains(&name),
                detail: None,
            }
        });
        all.collect()
    }

    const CPU: [&str; 3] = ["libopenh264", "libkvazaar", "libsvtav1"];
    const RTX: [&str; 6] = [
        "h264_nvenc",
        "hevc_nvenc",
        "av1_nvenc",
        "libopenh264",
        "libkvazaar",
        "libsvtav1",
    ];

    fn choice<'a>(plan: &'a Plan, key: &str, label: &str) -> &'a Choice {
        let field = plan.fields.iter().find(|f| f.key == key).unwrap();
        let mut all = field.choices.iter();
        all.find(|c| c.label.starts_with(label)).unwrap()
    }

    /// ทุกชุดค่าที่เป็นไปได้ต้องลงเอยที่แผนซึ่งไม่มีค่าที่ถูกปิด และวางแผนซ้ำแล้วไม่เปลี่ยนอีก
    #[test]
    fn every_combination_settles_on_allowed_values() {
        let mut count = 0;
        for machine in [
            machine(&CPU),
            machine(&RTX),
            machine(&["av1_amf", "libsvtav1", "libopenh264", "libkvazaar"]),
        ] {
            for container in Container::VIDEO {
                for codec in [Codec::H264, Codec::H265, Codec::Av1] {
                    for backend in [
                        None,
                        Some(EncoderBackend::Nvenc),
                        Some(EncoderBackend::Amf),
                        Some(EncoderBackend::QuickSync),
                        Some(EncoderBackend::Software),
                    ] {
                        for short_side in [None, Some(4320), Some(720), Some(1080)] {
                            for (ten_bit, profile) in [
                                (false, Profile::Main10),
                                (true, Profile::Main),
                                (true, Profile::High),
                                (false, Profile::Auto),
                            ] {
                                for audio_codec in [
                                    AudioCodec::Aac,
                                    AudioCodec::Opus,
                                    AudioCodec::Flac,
                                    AudioCodec::Pcm,
                                ] {
                                    let wanted = ExportOptions {
                                        container,
                                        codec,
                                        short_side,
                                        backend,
                                        ten_bit,
                                        profile,
                                        audio_codec,
                                        sample_rate: Some(44_100),
                                        ..ExportOptions::default()
                                    };
                                    let p = plan(&PROJECT, 300, wanted.clone(), Some(&machine));
                                    assert!(p.encoder.is_some(), "{wanted:?}");
                                    for f in &p.fields {
                                        assert!(f.choices[f.selected].blocked.is_none(), "{f:?}");
                                    }
                                    assert_eq!(p.adjusted.is_empty(), p.options == wanted);
                                    let again =
                                        plan(&PROJECT, 300, p.options.clone(), Some(&machine));
                                    assert!(again.adjusted.is_empty(), "{:?}", again.adjusted);
                                    assert_eq!(again.options, p.options);
                                    count += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(count, 3 * 3 * 3 * 5 * 4 * 4 * 4);
    }

    #[test]
    fn sound_files_need_no_encoder_and_fix_their_codec() {
        for container in Container::SOUND {
            let wanted = ExportOptions {
                container,
                ..ExportOptions::default()
            };
            let p = plan(&PROJECT, 300, wanted, None);
            assert!(p.sound_only && p.encoder.is_none() && p.bytes > 0);
            assert_eq!(Some(p.options.audio_codec), container.sound_codec());
            assert!(p.adjusted.is_empty() && p.fields.len() == 3);
        }
        let loud = ExportOptions {
            container: Container::Mp3,
            audio_kbps: 384,
            sample_rate: Some(96_000),
            ..ExportOptions::default()
        };
        let p = plan(&PROJECT, 300, loud, None);
        assert_eq!((p.options.audio_kbps, p.options.sample_rate), (320, None));
        assert_eq!(p.adjusted.len(), 2, "{:?}", p.adjusted);
        // ค่าของภาพยังอยู่เมื่อกลับไปส่งออกวิดีโอ
        assert_eq!(p.options.codec, Codec::H264);
    }

    #[test]
    fn choices_that_cannot_work_say_why() {
        let rtx = machine(&RTX);
        let with = |o: ExportOptions| plan(&PROJECT, 300, o, Some(&rtx));
        let p = with(ExportOptions::default());
        assert_eq!(p.encoder.as_deref(), Some("h264_nvenc"));
        assert!(choice(&p, "shortSide", "7680").blocked.is_some());
        assert!(choice(&p, "tenBit", "10").blocked.is_some());
        assert!(choice(&p, "profile", "Main 10").blocked.is_some());
        assert!(choice(&p, "audioCodec", "PCM").blocked.is_some());
        let intel = choice(&p, "backend", "การ์ดจอ Intel");
        assert!(intel.label.contains("ยังไม่ได้ทดสอบ") && intel.blocked.is_some());

        let p = with(ExportOptions {
            container: Container::Mov,
            codec: Codec::Av1,
            backend: Some(EncoderBackend::Amf),
            ..ExportOptions::default()
        });
        assert_eq!((p.options.codec, p.options.backend), (Codec::H264, None));
        assert_eq!(p.adjusted.len(), 2, "{:?}", p.adjusted);

        // การ์ดจอ AMD ข้าม AV1 1080p แต่ใช้ 720p ได้
        let amd = machine(&["av1_amf", "libsvtav1"]);
        let av1 = |short_side| {
            let o = ExportOptions {
                codec: Codec::Av1,
                short_side,
                ..ExportOptions::default()
            };
            plan(&PROJECT, 300, o, Some(&amd)).encoder.unwrap()
        };
        assert_eq!(av1(None), "libsvtav1");
        assert_eq!(av1(Some(720)), "av1_amf");

        let checking = plan(&PROJECT, 300, ExportOptions::default(), None);
        assert!(checking.encoder.is_none() && checking.bytes > 0);
    }

    #[test]
    fn builtin_presets_need_no_change_on_a_machine_without_a_gpu() {
        for preset in builtin_presets() {
            for size in [(1920, 1080), (1080, 1920), (1280, 720), (3840, 2160)] {
                let project = Settings {
                    width: size.0,
                    height: size.1,
                    ..PROJECT
                };
                let p = plan(&project, 300, preset.options.clone(), Some(&machine(&CPU)));
                assert!(p.adjusted.is_empty(), "{} {:?}", preset.name, p.adjusted);
                assert_eq!(p.options, preset.options);
            }
        }
    }

    #[test]
    fn sizes_keep_the_shape_and_stay_even() {
        let size = |w, h, side| {
            let project = Settings {
                width: w,
                height: h,
                ..PROJECT
            };
            output_size(&project, side)
        };
        assert_eq!(size(1920, 1080, None), (1920, 1080));
        assert_eq!(size(1920, 1080, Some(480)), (854, 480));
        assert_eq!(size(1080, 1920, Some(2160)), (2160, 3840));
        assert_eq!(size(1080, 1080, Some(720)), (720, 720));
    }

    #[test]
    fn frame_rates_convert_without_drift() {
        let fps = |num, den| FrameRate { num, den };
        // 30 → 60 ซ้ำทุกเฟรม, 60 → 30 เว้นเฟรม
        let list = |a, b, n: i64| -> Vec<i64> {
            (0..output_frames(a, b, n))
                .map(|f| source_frame(a, b, f))
                .collect()
        };
        assert_eq!(list(fps(30, 1), fps(60, 1), 3), [0, 0, 1, 1, 2, 2]);
        assert_eq!(list(fps(60, 1), fps(30, 1), 5), [0, 2, 4]);
        assert_eq!(list(fps(30, 1), fps(24, 1), 5), [0, 1, 2, 3]);
        for a in RATES {
            for b in RATES {
                let (a, b) = (fps(a.0, a.1), fps(b.0, b.1));
                let all = list(a, b, 108_000);
                assert!(all.windows(2).all(|w| w[0] <= w[1]));
                assert!(*all.last().unwrap() < 108_000);
                if a == b {
                    assert_eq!(all.len(), 108_000);
                }
            }
        }
    }
}
