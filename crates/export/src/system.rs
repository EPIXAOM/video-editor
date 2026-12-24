//! คำสั่งของ Windows ที่ไม่มีใน std

/// กันเครื่อง sleep ระหว่างส่งออก มีผลกับ thread ที่สร้างเท่านั้น
pub struct StayAwake;

impl StayAwake {
    pub fn new() -> Self {
        set(true);
        Self
    }
}

impl Drop for StayAwake {
    fn drop(&mut self) {
        set(false);
    }
}

#[cfg(windows)]
fn set(awake: bool) {
    use windows_sys::Win32::System::Power::{
        ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
    };
    let flags = if awake { ES_SYSTEM_REQUIRED } else { 0 };
    // SAFETY: ไม่มีเงื่อนไขของหน่วยความจำ
    unsafe { SetThreadExecutionState(ES_CONTINUOUS | flags) };
}

#[cfg(not(windows))]
fn set(_: bool) {}
