//! ย้ายไฟล์ไป Recycle Bin ของ Windows

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use windows::Win32::Foundation::E_ABORT;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOFX_RECYCLEONDELETE,
    FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl,
    IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows::core::{HRESULT, HSTRING, PCWSTR, Ref, Result, implement};

#[derive(Debug, thiserror::Error)]
pub enum RecycleError {
    /// เช่น USB หรือไดรฟ์เครือข่าย ไฟล์ยังอยู่ที่เดิม ไม่ลบถาวรแทนให้
    #[error("the drive has no recycle bin")]
    NoBin,
    #[error("cannot move the file to the recycle bin: {0}")]
    Failed(String),
}

/// คืนตำแหน่งของไฟล์ใน Recycle Bin ถ้า Windows บอก
pub fn recycle(path: &Path) -> std::result::Result<Option<PathBuf>, RecycleError> {
    let path = path.to_owned();
    // คำสั่งนี้ของ Windows ใช้ได้เฉพาะใน thread แบบ STA จึงไม่ยืม thread ของใคร
    std::thread::spawn(move || {
        // SAFETY: เริ่มและจบ COM ใน thread เดียวกัน ทุก object ถูกปล่อยก่อนจบเพราะอยู่ใน `delete`
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
                .ok()
                .map_err(|e| RecycleError::Failed(e.to_string()))?;
            let result = delete(&path);
            CoUninitialize();
            result
        }
    })
    .join()
    .unwrap_or_else(|_| Err(RecycleError::Failed("the worker stopped".into())))
}

#[derive(Default)]
struct Seen {
    no_bin: Cell<bool>,
    moved: RefCell<Option<PathBuf>>,
}

/// # Safety
/// ต้องเรียกใน thread ที่เริ่ม COM แบบ STA แล้ว
unsafe fn delete(path: &Path) -> std::result::Result<Option<PathBuf>, RecycleError> {
    let seen = Rc::new(Seen::default());
    let sink: IFileOperationProgressSink = Sink(Rc::clone(&seen)).into();
    // SAFETY: ผู้เรียกรับรองว่าเริ่ม COM แล้ว
    let done = unsafe {
        (|| -> Result<()> {
            let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            operation.SetOperationFlags(
                FOF_ALLOWUNDO
                    | FOF_NOCONFIRMATION
                    | FOF_NOERRORUI
                    | FOF_SILENT
                    | FOFX_RECYCLEONDELETE,
            )?;
            let item: IShellItem =
                SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
            operation.DeleteItem(&item, &sink)?;
            operation.PerformOperations()
        })()
    };
    if seen.no_bin.get() {
        return Err(RecycleError::NoBin);
    }
    done.map_err(|e| RecycleError::Failed(e.to_string()))?;
    // Windows ตอบว่าสำเร็จแม้ไฟล์ถูกโปรแกรมอื่นเปิดค้างไว้
    if path.exists() {
        return Err(RecycleError::Failed("the file is still there".into()));
    }
    Ok(seen.moved.take())
}

#[implement(IFileOperationProgressSink)]
struct Sink(Rc<Seen>);

impl IFileOperationProgressSink_Impl for Sink_Impl {
    /// ถ้าลงถังขยะไม่ได้ Windows จะลบถาวรแทน จึงหยุดไว้ก่อน
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
            self.0.no_bin.set(true);
            return Err(E_ABORT.into());
        }
        Ok(())
    }

    fn PostDeleteItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: HRESULT,
        created: Ref<IShellItem>,
    ) -> Result<()> {
        if let Some(item) = created.as_ref() {
            // SAFETY: ข้อความที่ได้เป็นของเรา อ่านแล้วคืนหน่วยความจำครั้งเดียว
            unsafe {
                let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
                let path = name.to_string().ok().map(PathBuf::from);
                CoTaskMemFree(Some(name.0.cast()));
                *self.0.moved.borrow_mut() = path;
            }
        }
        Ok(())
    }

    fn StartOperations(&self) -> Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
    ) -> Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_file_moves_to_the_real_recycle_bin_with_its_content() {
        let name = format!("ทดสอบถังขยะ {}.txt", uuid::Uuid::new_v4());
        let file = std::env::temp_dir().join(name);
        std::fs::write(&file, "สวัสดี").unwrap();
        let moved = recycle(&file).unwrap().expect("Windows says where it went");
        assert!(!file.exists());
        assert!(
            moved.to_string_lossy().contains("$Recycle.Bin"),
            "{moved:?}"
        );
        assert_eq!(std::fs::read_to_string(&moved).unwrap(), "สวัสดี");
        // เก็บกวาดเฉพาะไฟล์ของ test นี้ ไฟล์ $I เก็บที่อยู่เดิมของไฟล์ $R คู่กัน
        let info = moved
            .file_name()
            .unwrap()
            .to_string_lossy()
            .replacen("$R", "$I", 1);
        std::fs::remove_file(&moved).unwrap();
        std::fs::remove_file(moved.with_file_name(info)).unwrap();
    }

    #[test]
    fn a_missing_file_is_an_error() {
        let file = std::env::temp_dir().join(format!("{}.txt", uuid::Uuid::new_v4()));
        assert!(matches!(recycle(&file), Err(RecycleError::Failed(_))));
    }
}
