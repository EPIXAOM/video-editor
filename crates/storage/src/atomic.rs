use crate::{Result, io_at};
use std::io::Write;
use std::path::Path;

/// เขียนไฟล์ชั่วคราวให้ลงดิสก์ก่อน แล้วจึงเปลี่ยนชื่อทับ
/// ถ้าไฟดับหรือโปรแกรมล่มกลางคัน ไฟล์เดิมยังสมบูรณ์
pub fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".saving");
    let temporary = path.with_file_name(name);
    let written = (|| {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, path)
    })();
    written.map_err(|e| {
        let _ = std::fs::remove_file(&temporary);
        io_at(path)(e)
    })
}
