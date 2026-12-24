//! ทุกอย่างที่คุยกับ FFmpeg และ FFprobe อยู่ใน crate นี้
//! FFmpeg ทำงานเป็น process แยก ไฟล์เสียจึงทำให้โปรแกรมหลักล่มไม่ได้

pub mod cache;
pub mod decode;
pub mod encoders;
mod error;
pub mod import;
pub mod pipe;
pub mod probe;
pub mod process;
pub mod proxy;
pub mod relink;
pub mod still;
pub mod test_pattern;
pub mod thumbnail;
pub mod timeline_audio;
pub mod timeline_video;
mod tools;
pub mod waveform;

pub use error::MediaError;
pub use tools::FfmpegTools;

pub type Result<T> = std::result::Result<T, MediaError>;
