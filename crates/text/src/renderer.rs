//! รับอักษรที่ DirectWrite จัดวางแล้วและเก็บเป็นเส้นรอบรูป

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::rc::Rc;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D1_FILL_MODE_WINDING};
use windows::Win32::Graphics::Direct2D::{ID2D1Factory, ID2D1Geometry};
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{BOOL, IUnknown, Ref, Result, implement};
use windows_numerics::Matrix3x2;

pub struct Piece {
    pub shape: ID2D1Geometry,
    /// สีของชั้นในอักษรสี เช่น Emoji `None` คือสีที่ผู้ใช้เลือก
    pub color: Option<D2D1_COLOR_F>,
    pub outlined: bool,
    pub filled: bool,
    /// จำนวนอักษรที่ฟอนต์ไม่มีรูป
    pub missing: usize,
}

#[implement(IDWriteTextRenderer)]
pub struct Collector {
    pub write: IDWriteFactory2,
    pub draw: ID2D1Factory,
    /// วาดเฉพาะอักษรก่อนตำแหน่งนี้ เป็นหน่วย UTF-16
    pub shown: u32,
    pub pieces: Rc<RefCell<Vec<Piece>>>,
}

impl Collector {
    /// SAFETY: `run` ต้องเป็นชุดอักษรที่ DirectWrite ส่งมาและยังไม่ถูกคืน
    unsafe fn shape(&self, run: &DWRITE_GLYPH_RUN, x: f32, y: f32) -> Result<ID2D1Geometry> {
        unsafe {
            let path = self.draw.CreatePathGeometry()?;
            let sink = path.Open()?;
            // เส้นของอักษรไทยหลายฟอนต์ทับกัน ถ้าใช้แบบสลับจะเป็นรู
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            if let Some(face) = &*run.fontFace {
                face.GetGlyphRunOutline(
                    run.fontEmSize,
                    run.glyphIndices,
                    (!run.glyphAdvances.is_null()).then_some(run.glyphAdvances),
                    (!run.glyphOffsets.is_null()).then_some(run.glyphOffsets),
                    run.glyphCount,
                    run.isSideways.as_bool(),
                    run.bidiLevel % 2 == 1,
                    &sink,
                )?;
            }
            sink.Close()?;
            let moved = Matrix3x2::translation(x, y);
            Ok(self.draw.CreateTransformedGeometry(&path, &moved)?.into())
        }
    }
}

impl IDWritePixelSnapping_Impl for Collector_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const c_void) -> Result<BOOL> {
        Ok(true.into())
    }

    fn GetCurrentTransform(&self, _: *const c_void, transform: *mut DWRITE_MATRIX) -> Result<()> {
        // SAFETY: DirectWrite ให้ที่เก็บมา
        unsafe {
            transform.write(DWRITE_MATRIX {
                m11: 1.0,
                m22: 1.0,
                ..DWRITE_MATRIX::default()
            });
        }
        Ok(())
    }

    fn GetPixelsPerDip(&self, _: *const c_void) -> Result<f32> {
        Ok(1.0)
    }
}

impl IDWriteTextRenderer_Impl for Collector_Impl {
    fn DrawGlyphRun(
        &self,
        _: *const c_void,
        x: f32,
        y: f32,
        mode: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        about: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        // SAFETY: DirectWrite รับรองว่าตัวชี้ใช้ได้ระหว่างการเรียกนี้ และ `clusterMap` ยาว `stringLength`
        unsafe {
            let (run, about) = (&*run, &*about);
            let visible = self.shown.saturating_sub(about.textPosition);
            let count = if visible >= about.stringLength {
                run.glyphCount
            } else {
                u32::from(*about.clusterMap.add(visible as usize))
            };
            if count == 0 {
                return Ok(());
            }
            let run = DWRITE_GLYPH_RUN {
                // ยืมใช้โดยไม่เพิ่มจำนวนอ้างอิง และ ManuallyDrop จะไม่คืนให้ซ้ำ
                fontFace: ManuallyDrop::new(std::ptr::read(&*run.fontFace)),
                fontEmSize: run.fontEmSize,
                glyphCount: count,
                glyphIndices: run.glyphIndices,
                glyphAdvances: run.glyphAdvances,
                glyphOffsets: run.glyphOffsets,
                isSideways: run.isSideways,
                bidiLevel: run.bidiLevel,
            };
            let glyphs = std::slice::from_raw_parts(run.glyphIndices, count as usize);
            let missing = glyphs.iter().filter(|g| **g == 0).count();
            let layers = self
                .write
                .TranslateColorGlyphRun(x, y, &run, None, mode, None, 0);
            let mut pieces = self.pieces.borrow_mut();
            pieces.push(Piece {
                shape: self.shape(&run, x, y)?,
                color: None,
                outlined: true,
                filled: layers.is_err(),
                missing,
            });
            // ไม่มีชั้นสีคืออักษรธรรมดา
            let Ok(layers) = layers else { return Ok(()) };
            while layers.MoveNext()?.as_bool() {
                let layer = &*layers.GetCurrentRun()?;
                pieces.push(Piece {
                    shape: self.shape(
                        &layer.glyphRun,
                        layer.baselineOriginX,
                        layer.baselineOriginY,
                    )?,
                    // 0xffff คือชั้นที่ใช้สีของข้อความ
                    color: (layer.paletteIndex != 0xffff).then_some(D2D1_COLOR_F {
                        r: layer.runColor.r,
                        g: layer.runColor.g,
                        b: layer.runColor.b,
                        a: layer.runColor.a,
                    }),
                    outlined: false,
                    filled: true,
                    missing: 0,
                });
            }
        }
        Ok(())
    }

    fn DrawUnderline(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_UNDERLINE,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }

    fn DrawStrikethrough(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_STRIKETHROUGH,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }

    fn DrawInlineObject(
        &self,
        _: *const c_void,
        _: f32,
        _: f32,
        _: Ref<IDWriteInlineObject>,
        _: BOOL,
        _: BOOL,
        _: Ref<IUnknown>,
    ) -> Result<()> {
        Ok(())
    }
}
