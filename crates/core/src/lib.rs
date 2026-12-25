//! แบบจำลองของ Project และกฎการแก้ไข crate นี้ไม่รู้จักไฟล์ FFmpeg หรือหน้าจอ

mod arrange;
pub mod audio;
pub mod color;
pub mod command;
pub mod edit;
pub mod effect;
pub mod export;
pub mod folder;
pub mod history;
pub mod marker;
pub mod media;
pub mod motion;
pub mod project;
mod retime;
mod sounds;
pub mod subtitle;
pub mod text;
pub mod time;
pub mod timeline;
pub mod transform;
pub mod transition;
mod voice;

pub use command::{Command, EditError};
pub use edit::TimelineCommand;
pub use history::History;
pub use project::{Project, Settings};
pub use time::Ticks;
