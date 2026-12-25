//! เล่น Timeline ให้ภาพตามเสียง และแสดงภาพนิ่ง ณ ตำแหน่งที่เลือก

mod engine;
pub mod microphone;
mod output;
mod session;
mod sound;

pub use engine::{Player, Sink};
pub use sound::mixed_sound;
use std::path::PathBuf;
use std::sync::Arc;
use ve_core::timeline::{Frame, TrackId};
use ve_media::MediaError;
use ve_media::decode::PreviewQuality;

/// ความเร็วการเล่นเป็นร้อยละของปกติ
pub const MIN_SPEED: u32 = 25;
pub const MAX_SPEED: u32 = 400;

/// พื้นที่หัวข้อความก่อนภาพ YUV420: หมายเลขเฟรม, token, กว้าง, สูง (u32 ละ 4 byte)
pub const HEADER_LEN: usize = 16;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreviewSource {
    pub quality: PreviewQuality,
    /// โฟลเดอร์ของ Proxy None คืออ่านต้นฉบับเสมอ
    pub proxies: Option<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
pub enum PlaybackError {
    #[error(transparent)]
    Media(#[from] MediaError),
    #[error("audio device: {0}")]
    Device(String),
    #[error("there is no microphone")]
    NoMicrophone,
    #[error("microphone: {0}")]
    Microphone(String),
    #[error("windows does not allow the microphone: {0}")]
    MicrophoneDenied(String),
}

/// ภาพและเสียงที่ออกไปแล้วในการเล่นครั้งหนึ่ง
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub shown: u64,
    /// ข้ามเพราะถอดรหัสหรือส่งไม่ทัน
    pub skipped: u64,
    /// จำนวนเฟรมที่ภาพช้ากว่าเสียงมากที่สุด
    pub worst_late: i64,
    /// จำนวนครั้งที่เสียงขาด
    pub gaps: u64,
}

#[derive(Debug, Clone)]
pub enum Event {
    Picture(Vec<u8>),
    State {
        playing: bool,
        frame: Frame,
        /// ค่าเดียวกับคำสั่งล่าสุด ผู้รับใช้ทิ้งข้อมูลที่ค้างมาจากคำสั่งก่อน
        token: u32,
        stats: Stats,
    },
    /// ยอดคลื่นซ้ายขวาหลังผ่าน Mixer ในช่วงที่เพิ่งดังไป 1.0 คือเต็มที่
    Levels {
        tracks: Vec<(TrackId, [f32; 2])>,
        master: [f32; 2],
    },
    Problem(Arc<PlaybackError>),
}
