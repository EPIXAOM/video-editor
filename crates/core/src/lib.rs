//! แบบจำลองของ Project และกฎการแก้ไข crate นี้ไม่รู้จักไฟล์ FFmpeg หรือหน้าจอ

mod arrange;
pub mod audio;
pub mod color;
pub mod command;
pub mod edit;
pub mod effect;
pub mod history;
pub mod media;
pub mod project;
mod retime;
pub mod time;
pub mod timeline;
pub mod transform;
pub mod transition;

pub use command::{Command, EditError};
pub use edit::TimelineCommand;
pub use history::History;
pub use project::{Project, Settings};
pub use time::Ticks;
