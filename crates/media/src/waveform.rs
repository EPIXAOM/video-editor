//! ความดังของเสียงตลอดไฟล์ สำหรับวาดบน Timeline

use crate::cache;
use crate::timeline_audio::{CHANNELS, PcmStream};
use crate::{FfmpegTools, Result};
use std::path::Path;
use ve_core::Ticks;
use ve_core::media::MediaRef;
use ve_core::timeline::NORMAL_SPEED;

/// หน้าจอใช้ค่าเดียวกันใน `services/waveforms.ts`
pub const PEAKS_PER_SECOND: u32 = 100;
const SAMPLE_RATE: u32 = 48_000;
const BLOCK: usize = (SAMPLE_RATE / PEAKS_PER_SECOND) as usize * CHANNELS;

/// ค่าสูงสุดของทุกช่องเสียงในแต่ละช่วง 10 ms โดย 255 คือดังสุด
pub fn load_or_create(tools: &FfmpegTools, media: &MediaRef, dir: &Path) -> Result<Vec<u8>> {
    let file = dir.join(format!("{}.peaks", media.fingerprint));
    if let Some(peaks) = cache::load(&file) {
        return Ok(peaks);
    }
    let mut stream = PcmStream::open(tools, media, Ticks(0), SAMPLE_RATE, NORMAL_SPEED)?;
    let mut peaks = Vec::new();
    let mut block = [0.0_f32; BLOCK];
    while !stream.ended() {
        block.fill(0.0);
        stream.mix_into(&mut block)?;
        let peak = block.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        peaks.push((peak.min(1.0) * 255.0).round() as u8);
    }
    cache::store(&file, &peaks);
    Ok(peaks)
}
