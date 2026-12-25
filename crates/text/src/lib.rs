//! วาดข้อความเป็นชั้นโปร่งใสด้วย DirectWrite และ Direct2D ของ Windows
//!
//! DirectWrite จัดสระและวรรณยุกต์ไทย ตัดบรรทัดไทยที่ขอบคำ และหาฟอนต์อื่นให้อักษรที่ฟอนต์หลักไม่มี
//! ทุกตัวอักษรถูกแปลงเป็นเส้นรอบรูปก่อนวาด ขอบกับตัวจึงตรงกันทุกพิกเซล

mod pixels;
mod renderer;

use renderer::{Collector, Piece};
use serde::Serialize;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock, PoisonError};
use ts_rs::TS;
use ve_core::text::{Align, Color, FALLBACK_FONT, Text};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_SOLID, D2D1_FACTORY_TYPE_MULTI_THREADED,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_LINE_JOIN_ROUND, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
    D2D1_STROKE_STYLE_PROPERTIES, D2D1CreateFactory, ID2D1Factory, ID2D1RenderTarget,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmap, IWICImagingFactory,
    WICBitmapCacheOnLoad,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoIncrementMTAUsage};
use windows::core::{BOOL, HSTRING, Interface, w};

#[derive(Debug, thiserror::Error)]
#[error("cannot draw text: {0}")]
pub struct TextError(#[from] windows::core::Error);

type Result<T> = std::result::Result<T, TextError>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct FontFamily {
    pub name: String,
    /// มีอักษรไทยในตัว ฟอนต์อื่นยังพิมพ์ไทยได้แต่จะใช้ตัวอักษรจากฟอนต์อื่นแทน
    pub thai: bool,
}

/// กรอบของข้อความเป็นพิกเซลของ Project นับจากกึ่งกลางภาพ ก่อนใช้ `Transform` ของคลิป
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[ts(export)]
pub struct TextBox {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    /// ข้อความล้นกรอบภาพ ส่วนที่ล้นถูกตัด
    pub clipped: bool,
}

/// ชื่อฟอนต์ทั้งหมดในเครื่อง เรียงตามชื่อ
pub fn font_families() -> Result<Vec<FontFamily>> {
    with_tools(|t| t.families())
}

/// ชื่อใน `names` ที่ไม่มีในเครื่อง ไม่ซ้ำ
pub fn missing_fonts<'a>(names: impl IntoIterator<Item = &'a str>) -> Result<Vec<String>> {
    let names: BTreeSet<&str> = names.into_iter().collect();
    with_tools(|t| {
        let fonts = t.collection(true)?;
        let mut missing = Vec::new();
        for name in names {
            if find_family(&fonts, name)?.is_none() {
                missing.push(name.to_owned());
            }
        }
        Ok(missing)
    })
}

/// กรอบของข้อความบนภาพ `width` × `height` ของ Project
pub fn measure(text: &Text, width: u32, height: u32) -> Result<TextBox> {
    with_tools(|t| {
        let layout = t.lay_out(text, width, height, 1.0)?;
        let [left, top, right, bottom] = layout.frame(text, 1.0).map(f64::from);
        let (cx, cy) = (f64::from(width) / 2.0, f64::from(height) / 2.0);
        Ok(TextBox {
            left: left - cx,
            top: top - cy,
            right: right - cx,
            bottom: bottom - cy,
            clipped: left < -0.5
                || top < -0.5
                || right > f64::from(width) + 0.5
                || bottom > f64::from(height) + 0.5,
        })
    })
}

/// จำนวนกลุ่มอักษรที่เห็นเมื่อพิมพ์ไปแล้วเป็นสัดส่วน `shown` สระและวรรณยุกต์นับรวมกับพยัญชนะของมัน
pub fn typed(text: &Text, shown: f64) -> Result<usize> {
    if shown >= 1.0 {
        return Ok(usize::MAX);
    }
    with_tools(|t| {
        let layout = t.lay_out(text, 1920, 1080, 1.0)?;
        Ok((layout.clusters()?.len() as f64 * shown.max(0.0)).round() as usize)
    })
}

/// วาดเป็นชั้น YUV420 (BT.709 ช่วงจำกัด) ตามด้วย Alpha ขนาดเท่า Y ต่อท้าย `out`
/// `ratio` คือขนาดภาพที่วาดเทียบกับ Project และ `typed` คือจำนวนกลุ่มอักษรที่ให้เห็น
pub fn draw(
    text: &Text,
    width: u32,
    height: u32,
    ratio: f64,
    typed: usize,
    out: &mut Vec<u8>,
) -> Result<()> {
    let picture = with_tools(|t| t.paint(text, width, height, ratio as f32, typed))?;
    pixels::write_layer(
        &picture,
        width as usize,
        height as usize,
        edge_color(text),
        out,
    );
    Ok(())
}

/// สีที่อยู่ขอบนอกสุด ใช้กับพิกเซลที่โปร่งใสทั้งหมดเพื่อไม่ให้เกิดขอบดำเมื่อย่อขยายชั้นนี้
fn edge_color(text: &Text) -> [u8; 3] {
    if text.shadow_opacity > 0.0 {
        text.shadow_color.0
    } else if text.background_opacity > 0.0 {
        text.background_color.0
    } else if text.outline_width > 0.0 {
        text.outline_color.0
    } else {
        text.color.0
    }
}

struct Tools {
    write: IDWriteFactory2,
    draw: ID2D1Factory,
    imaging: IWICImagingFactory,
}

// SAFETY: factory ของ DirectWrite และ Direct2D แบบ multi threaded ใช้ได้จากทุก thread
// factory ของ WIC สร้างใน MTA และทุกตัวถูกใช้ทีละ thread ภายใต้ Mutex
unsafe impl Send for Tools {}

/// ใช้ชุดเดียวทั้งโปรแกรมและไม่คืนจนจบ การคืนตอน thread ปิดตัวอาจเกิดหลัง Windows ปิด COM ไปแล้ว
fn with_tools<T>(work: impl FnOnce(&Tools) -> Result<T>) -> Result<T> {
    static TOOLS: OnceLock<Mutex<Option<Tools>>> = OnceLock::new();
    let tools = TOOLS.get_or_init(Mutex::default);
    let mut slot = tools.lock().unwrap_or_else(PoisonError::into_inner);
    let tools = match &mut *slot {
        Some(tools) => tools,
        None => {
            // สร้างใน thread ใหม่ซึ่งอยู่ใน MTA เสมอ thread ที่เรียกอาจเป็น thread ของหน้าต่างซึ่งเป็น STA
            let made = std::thread::scope(|s| s.spawn(Tools::new).join());
            let made = made.unwrap_or_else(|_| Err(windows::core::Error::empty().into()));
            slot.insert(made?)
        }
    };
    work(tools)
}

fn find_family(fonts: &IDWriteFontCollection, name: &str) -> Result<Option<u32>> {
    let (mut index, mut exists) = (0, BOOL(0));
    // SAFETY: ตัวชี้ทั้งสองเป็นตัวแปรในฟังก์ชันนี้
    unsafe { fonts.FindFamilyName(&HSTRING::from(name), &mut index, &mut exists)? };
    Ok(exists.as_bool().then_some(index))
}

struct Layout {
    layout: IDWriteTextLayout,
    /// มุมซ้ายบนของกรอบจัดบรรทัด เป็นพิกเซลของภาพ
    x: f32,
    y: f32,
    metrics: DWRITE_TEXT_METRICS,
}

impl Layout {
    /// กรอบที่ตัวอักษรใช้ เป็นพิกเซลของภาพ รวมส่วนที่ยื่นออกนอกบรรทัดเช่นวรรณยุกต์
    fn letters(&self, text: &Text, ratio: f32) -> [f32; 4] {
        let m = &self.metrics;
        let (left, top) = (self.x + m.left, self.y + m.top);
        let mut frame = [left, top, left + m.width, top + m.height];
        if m.width <= 0.0 {
            return frame;
        }
        // SAFETY: อ่านค่าจาก layout ที่สร้างสำเร็จแล้ว
        if let Ok(over) = unsafe { self.layout.GetOverhangMetrics() } {
            let edge = text.outline_width as f32 * ratio;
            let (right, bottom) = (m.layoutWidth + over.right, m.layoutHeight + over.bottom);
            let ink = [
                self.x - over.left - edge,
                self.y - over.top - edge,
                self.x + right + edge,
                self.y + bottom + edge,
            ];
            frame = [
                frame[0].min(ink[0]),
                frame[1].min(ink[1]),
                frame[2].max(ink[2]),
                frame[3].max(ink[3]),
            ];
        }
        frame
    }

    /// กรอบทั้งหมดที่วาด รวมพื้นหลังถ้ามี แต่ไม่รวมเงา
    fn frame(&self, text: &Text, ratio: f32) -> [f32; 4] {
        if text.background_opacity > 0.0 {
            self.background(text, ratio)
        } else {
            self.letters(text, ratio)
        }
    }

    /// คลุมทุกส่วนของตัวอักษร ตัวเอียงและขอบหนาจึงไม่โผล่พ้นพื้นหลัง
    fn background(&self, text: &Text, ratio: f32) -> [f32; 4] {
        let pad = text.background_padding as f32 * ratio;
        let [left, top, right, bottom] = self.letters(text, ratio);
        [left - pad, top - pad, right + pad, bottom + pad]
    }

    /// ความยาวของแต่ละกลุ่มอักษรเป็นหน่วย UTF-16
    fn clusters(&self) -> Result<Vec<usize>> {
        let mut count = 0;
        // SAFETY: ครั้งแรกถามจำนวน ครั้งที่สองให้ที่เก็บขนาดเท่านั้น
        let clusters = unsafe {
            let _ = self.layout.GetClusterMetrics(None, &mut count);
            let mut clusters = vec![DWRITE_CLUSTER_METRICS::default(); count as usize];
            self.layout
                .GetClusterMetrics(Some(&mut clusters), &mut count)?;
            clusters
        };
        Ok(clusters.iter().map(|c| usize::from(c.length)).collect())
    }

    /// (ความสูง, ระยะจากบนถึงเส้นฐาน, จำนวนอักษร) ของแต่ละบรรทัด
    fn lines(&self) -> Result<Vec<(f32, f32, u32)>> {
        let mut count = 0;
        // SAFETY: เหมือน `clusters`
        let lines = unsafe {
            let _ = self.layout.GetLineMetrics(None, &mut count);
            let mut lines = vec![DWRITE_LINE_METRICS::default(); count as usize];
            self.layout.GetLineMetrics(Some(&mut lines), &mut count)?;
            lines
        };
        let line = |l: &DWRITE_LINE_METRICS| (l.height, l.baseline, l.length);
        Ok(lines.iter().map(line).collect())
    }
}

impl Tools {
    fn new() -> Result<Self> {
        // SAFETY: เปิด MTA ของ process ก่อนใช้ COM และไม่ปิดจนจบโปรแกรม
        unsafe {
            CoIncrementMTAUsage()?;
            Ok(Self {
                write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                draw: D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)?,
                imaging: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?,
            })
        }
    }

    /// `refresh` จริงคือตรวจฟอนต์ที่เพิ่งติดตั้งหรือถอนด้วย
    fn collection(&self, refresh: bool) -> Result<IDWriteFontCollection> {
        let mut fonts = None;
        // SAFETY: ตัวชี้เป็นตัวแปรในฟังก์ชันนี้
        unsafe { self.write.GetSystemFontCollection(&mut fonts, refresh)? };
        Ok(fonts.ok_or_else(windows::core::Error::empty)?)
    }

    fn families(&self) -> Result<Vec<FontFamily>> {
        let fonts = self.collection(true)?;
        let mut families = Vec::new();
        // SAFETY: ลำดับอยู่ในจำนวนที่ collection บอก และที่เก็บชื่อยาวพอสำหรับ NUL
        unsafe {
            for index in 0..fonts.GetFontFamilyCount() {
                let family = fonts.GetFontFamily(index)?;
                let names = family.GetFamilyNames()?;
                let (mut at, mut exists) = (0, BOOL(0));
                names.FindLocaleName(w!("en-us"), &mut at, &mut exists)?;
                let at = if exists.as_bool() { at } else { 0 };
                let mut name = vec![0; names.GetStringLength(at)? as usize + 1];
                names.GetString(at, &mut name)?;
                name.pop();
                let regular = family.GetFirstMatchingFont(
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                )?;
                families.push(FontFamily {
                    name: String::from_utf16_lossy(&name),
                    thai: regular.HasCharacter('ก' as u32)?.as_bool(),
                });
            }
        }
        families.sort_by_key(|f| f.name.to_lowercase());
        families.dedup_by(|a, b| a.name == b.name);
        Ok(families)
    }

    fn lay_out(&self, text: &Text, width: u32, height: u32, ratio: f32) -> Result<Layout> {
        let fonts = self.collection(false)?;
        let family = match find_family(&fonts, &text.font)? {
            Some(_) => &text.font,
            None => FALLBACK_FONT,
        };
        let content = text.content.replace("\r\n", "\n");
        let units: Vec<u16> = content.encode_utf16().collect();
        let (width, height) = (width as f32, height as f32);
        let room = (width * text.wrap as f32 / 100.0).max(1.0);
        // SAFETY: ทุกวัตถุสร้างจาก factory และ `units` อยู่จนสร้างเสร็จ
        unsafe {
            let format = self.write.CreateTextFormat(
                &HSTRING::from(family),
                None,
                if text.bold {
                    DWRITE_FONT_WEIGHT_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                if text.italic {
                    DWRITE_FONT_STYLE_ITALIC
                } else {
                    DWRITE_FONT_STYLE_NORMAL
                },
                DWRITE_FONT_STRETCH_NORMAL,
                (text.size as f32 * ratio).max(0.5),
                w!("th-th"),
            )?;
            format.SetTextAlignment(match text.align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            let layout = self.write.CreateTextLayout(&units, &format, room, height)?;
            let mut layout = Layout {
                layout,
                x: (width - room) / 2.0,
                y: 0.0,
                metrics: DWRITE_TEXT_METRICS::default(),
            };
            let spacing = text.line_spacing as f32 / 100.0;
            if spacing != 1.0
                && let Some(&(line, baseline, _)) = layout.lines()?.first()
            {
                // แบ่งที่ว่างที่เพิ่มไว้เหนือและใต้บรรทัดเท่ากัน ข้อความจึงยังอยู่กลางพื้นหลัง
                let above = (baseline + (spacing - 1.0) * line / 2.0) / baseline;
                let proportional = DWRITE_LINE_SPACING {
                    method: DWRITE_LINE_SPACING_METHOD_PROPORTIONAL,
                    height: spacing,
                    baseline: above,
                    leadingBefore: 0.0,
                    fontLineGapUsage: DWRITE_FONT_LINE_GAP_USAGE_DEFAULT,
                };
                layout
                    .layout
                    .cast::<IDWriteTextLayout3>()?
                    .SetLineSpacing(&proportional)?;
            }
            layout.layout.GetMetrics(&mut layout.metrics)?;
            layout.y = (height - layout.metrics.height) / 2.0;
            Ok(layout)
        }
    }

    fn pieces(&self, layout: &Layout, typed: usize) -> Result<Vec<Piece>> {
        let shown = if typed == usize::MAX {
            u32::MAX
        } else {
            layout.clusters()?.iter().take(typed).sum::<usize>() as u32
        };
        let pieces = Rc::new(RefCell::new(Vec::new()));
        let collector: IDWriteTextRenderer = Collector {
            write: self.write.clone(),
            draw: self.draw.clone(),
            shown,
            pieces: Rc::clone(&pieces),
        }
        .into();
        // SAFETY: `collector` ถูกเรียกเฉพาะระหว่างคำสั่งนี้
        unsafe { layout.layout.Draw(None, &collector, layout.x, layout.y)? };
        drop(collector);
        Ok(pieces.take())
    }

    fn paint(
        &self,
        text: &Text,
        width: u32,
        height: u32,
        ratio: f32,
        typed: usize,
    ) -> Result<Vec<u8>> {
        let layout = self.lay_out(text, width, height, ratio)?;
        let pieces = self.pieces(&layout, typed)?;
        // SAFETY: ทุกวัตถุสร้างจาก factory และ `bitmap` อยู่จนอ่านพิกเซลเสร็จ
        unsafe {
            let bitmap = self.imaging.CreateBitmap(
                width,
                height,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let target = self.draw.CreateWicBitmapRenderTarget(
                &bitmap,
                &D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    usage: D2D1_RENDER_TARGET_USAGE_NONE,
                    minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
                },
            )?;
            target.BeginDraw();
            target.Clear(None);
            let fill = brush(&target, text.color)?;
            if text.outline_width > 0.0 {
                let round = self.draw.CreateStrokeStyle(
                    &D2D1_STROKE_STYLE_PROPERTIES {
                        startCap: D2D1_CAP_STYLE_ROUND,
                        endCap: D2D1_CAP_STYLE_ROUND,
                        dashCap: D2D1_CAP_STYLE_ROUND,
                        lineJoin: D2D1_LINE_JOIN_ROUND,
                        miterLimit: 1.0,
                        dashStyle: D2D1_DASH_STYLE_SOLID,
                        dashOffset: 0.0,
                    },
                    None,
                )?;
                let edge = brush(&target, text.outline_color)?;
                // ครึ่งในของเส้นถูกตัวอักษรทับ
                let thick = text.outline_width as f32 * ratio * 2.0;
                for piece in pieces.iter().filter(|p| p.outlined) {
                    target.DrawGeometry(&piece.shape, &edge, thick, &round);
                }
            }
            for piece in pieces.iter().filter(|p| p.filled) {
                match piece.color {
                    None => target.FillGeometry(&piece.shape, &fill, None),
                    Some(color) => {
                        let own = target.CreateSolidColorBrush(&color, None)?;
                        target.FillGeometry(&piece.shape, &own, None);
                    }
                }
            }
            target.EndDraw(None, None)?;
            let mut picture = read(&bitmap, width, height)?;
            if text.shadow_opacity > 0.0 {
                let angle = text.shadow_angle.to_radians();
                let distance = text.shadow_distance * f64::from(ratio);
                pixels::add_shadow(
                    &mut picture,
                    width as usize,
                    &pixels::Shadow {
                        color: text.shadow_color.0,
                        opacity: text.shadow_opacity / 100.0,
                        dx: (distance * angle.sin()).round() as isize,
                        dy: (-distance * angle.cos()).round() as isize,
                        radius: text.shadow_softness * f64::from(ratio),
                    },
                );
            }
            if text.background_opacity > 0.0 && !text.content.trim().is_empty() {
                target.BeginDraw();
                target.Clear(None);
                let [left, top, right, bottom] = layout.background(text, ratio);
                let radius = text.background_radius as f32 * ratio;
                let radius = radius.min((right - left) / 2.0).min((bottom - top) / 2.0);
                let shape = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left,
                        top,
                        right,
                        bottom,
                    },
                    radiusX: radius,
                    radiusY: radius,
                };
                let paper = brush(&target, text.background_color)?;
                paper.SetOpacity(text.background_opacity as f32 / 100.0);
                target.FillRoundedRectangle(&shape, &paper);
                target.EndDraw(None, None)?;
                pixels::put_under(&mut picture, &read(&bitmap, width, height)?);
            }
            Ok(picture)
        }
    }
}

fn brush(target: &ID2D1RenderTarget, Color(rgb): Color) -> Result<ID2D1SolidColorBrush> {
    let [r, g, b] = rgb.map(|v| f32::from(v) / 255.0);
    // SAFETY: สีเป็นตัวแปรในฟังก์ชันนี้
    Ok(unsafe { target.CreateSolidColorBrush(&D2D1_COLOR_F { r, g, b, a: 1.0 }, None)? })
}

/// พิกเซล BGRA แบบคูณ Alpha แล้ว ชิดกันทุกแถว
fn read(bitmap: &IWICBitmap, width: u32, height: u32) -> Result<Vec<u8>> {
    let mut pixels = vec![0; width as usize * height as usize * 4];
    // SAFETY: ที่เก็บมีขนาดเท่าภาพพอดี
    unsafe { bitmap.CopyPixels(std::ptr::null(), width * 4, &mut pixels)? };
    Ok(pixels)
}

/// ใช้ในการทดสอบ: (จำนวนอักษรที่ไม่มีรูปในฟอนต์ใดเลย, เนื้อหาแยกตามบรรทัด)
#[doc(hidden)]
pub fn inspect(text: &Text, width: u32, height: u32) -> Result<(usize, Vec<String>)> {
    with_tools(|t| {
        let layout = t.lay_out(text, width, height, 1.0)?;
        let missing = t.pieces(&layout, usize::MAX)?;
        let missing = missing.iter().map(|p| p.missing).sum();
        let units: Vec<u16> = text.content.encode_utf16().collect();
        let mut from = 0;
        let mut lines = Vec::new();
        for (.., length) in layout.lines()? {
            let to = (from + length as usize).min(units.len());
            lines.push(String::from_utf16_lossy(&units[from..to]));
            from = to;
        }
        Ok((missing, lines))
    })
}
