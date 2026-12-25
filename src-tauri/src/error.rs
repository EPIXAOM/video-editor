use serde::Serialize;
use ts_rs::TS;
use ve_core::EditError;
use ve_core::project::SettingsError;
use ve_media::MediaError;
use ve_storage::StorageError;

/// Error ที่ส่งให้หน้าจอ: เกิดอะไรขึ้น และผู้ใช้ทำอะไรได้
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct UserError {
    pub code: &'static str,
    pub message: String,
    pub hint: String,
    pub detail: String,
}

impl UserError {
    pub fn internal(detail: impl std::fmt::Display) -> Self {
        Self::logged(
            "INTERNAL",
            "โปรแกรมทำงานผิดพลาดภายใน",
            "ลองอีกครั้ง ถ้ายังเกิดซ้ำให้ส่งไฟล์ log ให้ผู้พัฒนา",
            detail,
        )
    }

    pub fn no_project() -> Self {
        Self::logged(
            "NO_PROJECT",
            "ยังไม่ได้เปิดโปรเจกต์",
            "สร้างหรือเปิดโปรเจกต์ก่อน",
            "no session",
        )
    }

    pub fn logged(
        code: &'static str,
        message: &str,
        hint: &str,
        detail: impl std::fmt::Display,
    ) -> Self {
        let detail = detail.to_string();
        tracing::warn!(code, "{detail}");
        Self {
            code,
            message: message.into(),
            hint: hint.into(),
            detail,
        }
    }
}

impl From<MediaError> for UserError {
    fn from(e: MediaError) -> Self {
        Self::media(&e)
    }
}

impl UserError {
    pub fn media(e: &MediaError) -> Self {
        let (message, hint) = match e {
            MediaError::ToolsMissing { .. } => (
                "ไม่พบ FFmpeg ซึ่งใช้อ่านและเขียนวิดีโอ",
                "ติดตั้งโปรแกรมใหม่ หรือถ้ากำลังพัฒนาให้รัน scripts/fetch-ffmpeg.ps1",
            ),
            MediaError::FileMissing(_) => (
                "ไม่พบไฟล์ อาจถูกย้าย ลบ หรือเปลี่ยนชื่อ",
                "ตรวจว่าไฟล์ยังอยู่ที่เดิม หรือเลือกไฟล์ใหม่",
            ),
            MediaError::UnsupportedType(_) => (
                "โปรแกรมไม่รองรับไฟล์ชนิดนี้",
                "ใช้ไฟล์ MP4, MKV, MOV, AVI, WebM, GIF, MP3, WAV, FLAC, AAC, PNG, JPG หรือ WEBP",
            ),
            MediaError::IsFolder(_) => ("นี่คือโฟลเดอร์ ไม่ใช่ไฟล์", "เลือกไฟล์ที่อยู่ข้างใน"),
            MediaError::Spawn { .. } => (
                "เปิด FFmpeg ไม่ได้",
                "ตรวจว่าโปรแกรมป้องกันไวรัสไม่ได้กัก ffmpeg.exe ไว้",
            ),
            MediaError::Failed { .. } | MediaError::BadProbe(_) => (
                "อ่านหรือเขียนไฟล์นี้ไม่ได้ ไฟล์อาจเสียหายหรือใช้รูปแบบที่ไม่รองรับ",
                "ลองเปิดไฟล์ในโปรแกรมเล่นวิดีโออื่น ถ้าเปิดไม่ได้แปลว่าไฟล์เสียหาย",
            ),
            MediaError::NoVideo(_) => ("ไฟล์นี้ไม่มีภาพวิดีโอ", "เลือกไฟล์อื่น"),
            MediaError::NoFrame { .. } => ("ไม่มีภาพที่ตำแหน่งนี้", "เลือกตำแหน่งที่อยู่ภายในความยาวของวิดีโอ"),
            MediaError::Io(e) => explain_io(e),
            MediaError::Render(_) => (
                "การ์ดจอซ้อนภาพไม่สำเร็จ ภาพที่เห็นยังไม่มีการย่อขยาย หมุน และตัดขอบ",
                "อัปเดตไดรเวอร์การ์ดจอ แล้วเปิดโปรแกรมใหม่",
            ),
        };
        Self::logged(e.code(), message, hint, e)
    }
}

fn explain_io(e: &std::io::Error) -> (&'static str, &'static str) {
    use std::io::ErrorKind;
    match e.kind() {
        ErrorKind::PermissionDenied => (
            "ไม่มีสิทธิ์อ่านหรือเขียนไฟล์นี้ หรือโปรแกรมอื่นกำลังใช้อยู่",
            "ปิดโปรแกรมที่ใช้ไฟล์นี้ หรือเลือกโฟลเดอร์อื่น",
        ),
        ErrorKind::StorageFull => ("พื้นที่ดิสก์เต็ม", "ลบไฟล์ที่ไม่ใช้ หรือเลือกไดรฟ์อื่น"),
        ErrorKind::NotFound => ("ไม่พบไฟล์หรือโฟลเดอร์", "ตรวจว่าไดรฟ์ยังต่ออยู่และโฟลเดอร์ไม่ได้ถูกย้าย"),
        _ => ("อ่านหรือเขียนไฟล์ไม่ได้", "ตรวจพื้นที่ดิสก์และสิทธิ์ของโฟลเดอร์"),
    }
}

impl From<StorageError> for UserError {
    fn from(e: StorageError) -> Self {
        let (code, message, hint) = match &e {
            StorageError::NotFound(_) => (
                "PROJECT_MISSING",
                "ไม่พบไฟล์โปรเจกต์ อาจถูกย้าย ลบ หรือเปลี่ยนชื่อ",
                "กด \"เปิดโปรเจกต์\" แล้วเลือกตำแหน่งใหม่ของไฟล์",
            ),
            StorageError::Corrupted(_) => (
                "PROJECT_CORRUPTED",
                "ไฟล์โปรเจกต์เสียหายหรือไม่ใช่ไฟล์ของโปรแกรมนี้",
                "เลือกไฟล์อื่น หรือใช้สำเนาที่เคยเก็บไว้ วิดีโอต้นฉบับไม่ได้รับผลกระทบ",
            ),
            StorageError::NewerVersion { .. } => (
                "PROJECT_NEWER",
                "โปรเจกต์นี้สร้างจากโปรแกรมเวอร์ชันใหม่กว่า",
                "อัปเดตโปรแกรมแล้วเปิดอีกครั้ง ไฟล์ไม่ได้ถูกแก้ไข",
            ),
            StorageError::BadPreset(_) => (
                "PRESET_CORRUPTED",
                "ใช้ Preset นี้ไม่ได้ ไฟล์เสียหาย ไม่ครบ หรือไม่ใช่ Preset ของโปรแกรมนี้",
                "ขอไฟล์ใหม่จากผู้ส่ง หรือส่งออกใหม่จากเครื่องเดิม Preset และโปรเจกต์ที่มีอยู่ไม่ถูกแก้",
            ),
            StorageError::NewerPreset(_) => (
                "PRESET_NEWER",
                "Preset นี้สร้างจากโปรแกรมเวอร์ชันใหม่กว่า",
                "อัปเดตโปรแกรมแล้วนำเข้าอีกครั้ง",
            ),
            StorageError::UnknownPreset(_) => (
                "PRESET_MISSING",
                "ไม่พบ Preset นี้ อาจถูกลบไปแล้ว",
                "เลือก Preset อื่นจากรายการ",
            ),
            StorageError::PresetName => (
                "PRESET_NAME",
                "ชื่อ Preset ต้องยาว 1 ถึง 60 ตัวอักษร",
                "พิมพ์ชื่อใหม่แล้วลองอีกครั้ง",
            ),
            StorageError::Io { source, .. } => {
                let (message, hint) = explain_io(source);
                ("IO_ERROR", message, hint)
            }
            StorageError::Database(_) => (
                "DATABASE_ERROR",
                "เข้าถึงข้อมูลของโปรแกรมไม่ได้",
                "ปิดแล้วเปิดโปรแกรมใหม่ ไฟล์โปรเจกต์ไม่ได้รับผลกระทบ",
            ),
        };
        Self::logged(code, message, hint, &e)
    }
}

impl From<SettingsError> for UserError {
    fn from(e: SettingsError) -> Self {
        let message = match e {
            SettingsError::Size => "ความกว้างและความสูงต้องเป็นเลขคู่ ตั้งแต่ 16 ถึง 8192",
            SettingsError::FrameRate => "Frame Rate ต้องอยู่ระหว่าง 1 ถึง 120",
            SettingsError::SampleRate => "Sample Rate ต้องเป็น 44100 หรือ 48000",
        };
        Self::logged("BAD_SETTINGS", message, "แก้ค่าแล้วลองอีกครั้ง", &e)
    }
}

impl From<EditError> for UserError {
    fn from(e: EditError) -> Self {
        const RETRY: &str = "เลือกรายการแล้วลองอีกครั้ง";
        let (message, hint) = match e {
            EditError::BadSettings(e) => return e.into(),
            EditError::UnknownMedia(_) => ("ไม่พบไฟล์นี้ในโปรเจกต์", RETRY),
            EditError::UnknownClip(_) => ("ไม่พบคลิปนี้บน Timeline", RETRY),
            EditError::MediaInUse(_) => (
                "นำออกไม่ได้ เพราะไฟล์นี้ถูกใช้อยู่บน Timeline",
                "ลบคลิปของไฟล์นี้ออกจาก Timeline ก่อน แล้วลองอีกครั้ง",
            ),
            EditError::UnknownLength(_) => (
                "วางไฟล์นี้บน Timeline ไม่ได้ เพราะไฟล์ไม่ได้ระบุความยาว",
                "แปลงไฟล์เป็น MP4 ด้วยโปรแกรมอื่นแล้วนำเข้าใหม่",
            ),
            EditError::DoesNotFit(_) => (
                "ใช้ไฟล์นี้แทนไม่ได้ เพราะเป็นคนละชนิดหรือสั้นกว่าช่วงที่ตัดไว้",
                "เลือกไฟล์เดิมที่ถูกย้าย หรือไฟล์ชนิดเดียวกันที่ยาวเท่าเดิมขึ้นไป",
            ),
            EditError::UnknownTrack(_) => ("ไม่พบ track นี้", RETRY),
            EditError::NotText(_) => ("คลิปที่เลือกไม่ใช่ข้อความ", "เลือกคลิปข้อความบน Timeline แล้วลองอีกครั้ง"),
            EditError::Locked(_) => (
                "ทำไม่ได้ เพราะต้องแก้หรือเลื่อนคลิปใน track ที่ล็อกไว้",
                "ปลดล็อก track ที่มีรูปกุญแจ แล้วลองอีกครั้ง",
            ),
            EditError::LastTrack => (
                "ลบไม่ได้ เพราะต้องมี track ภาพและ track เสียงอย่างน้อยอย่างละหนึ่ง",
                "เพิ่ม track ชนิดเดียวกันก่อน แล้วจึงลบ track นี้",
            ),
            EditError::WrongTrack => (
                "วางคลิปนี้ใน track นั้นไม่ได้ เพราะเป็นคนละชนิด",
                "ลากคลิปภาพไปที่ track ภาพ และคลิปเสียงไปที่ track เสียง",
            ),
            EditError::BadName => ("ชื่อ track ต้องยาว 1 ถึง 40 ตัวอักษร", "พิมพ์ชื่อใหม่แล้วกด Enter"),
            EditError::Occupied => (
                "ย้ายไปที่นั้นไม่ได้ เพราะมีคลิปอื่นอยู่",
                "ย้ายไปที่ว่าง หรือย้ายทีละคลิปเพื่อสลับลำดับ",
            ),
            EditError::BadSpeed => (
                "ตั้งความเร็วได้ตั้งแต่ 10% ถึง 1000% และภาพนิ่งเปลี่ยนความเร็วไม่ได้",
                "พิมพ์ค่าใหม่ในช่องความเร็ว",
            ),
            EditError::UnknownEffect(_) => ("ไม่พบ Effect นี้ในคลิป", RETRY),
            EditError::UnknownTransition(_) => ("ไม่มี Transition ที่ขอบนี้ของคลิป", RETRY),
            EditError::UnknownFilter(_) => ("ไม่พบ Filter นี้ใน track", RETRY),
            EditError::TooManyFilters => (
                "ใส่ Filter ได้ไม่เกิน 32 ตัวต่อหนึ่ง track",
                "ลบ Filter ที่ไม่ใช้ออกก่อน",
            ),
            EditError::UnknownParam(_) => {
                ("ไม่มีค่าที่ต้องการปรับ", "ปรับค่าจากแผงรายละเอียดของคลิปหรือหน้า Audio")
            }
            EditError::NoSuchSound => (
                "เลือกแทร็กเสียงนี้ไม่ได้ เพราะไฟล์ไม่มี หรือคลิปจะไม่เหลืออะไรเลย",
                "ถ้าต้องการลบคลิป ให้เลือกคลิปแล้วกด Delete",
            ),
            EditError::NothingToLink => (
                "ไม่มีเสียงที่แยกไว้ของไฟล์เดียวกันให้รวม",
                "คลิกขวาที่คลิปแล้วเลือกแทร็กเสียงของไฟล์ เพื่อดึงเสียงออกมาใหม่",
            ),
            EditError::SoundBlocked => (
                "รวมเสียงไม่ได้ เพราะมีคลิปอื่นขวางอยู่ใน track เสียง",
                "ย้ายคลิปที่อยู่ตรงกับคลิปภาพไป track อื่น แล้วลองอีกครั้ง",
            ),
            EditError::UnknownMarker(_) => ("ไม่พบ Marker นี้", RETRY),
            EditError::TooManyMarkers => ("มี Marker ได้ไม่เกิน 2,000 จุด", "ลบ Marker ที่ไม่ใช้ออกก่อน"),
            EditError::TooManyCues => (
                "ไฟล์นี้มีคำบรรยายเกิน 20,000 บรรทัด",
                "แบ่งเป็นหลายไฟล์แล้วนำเข้าทีละไฟล์",
            ),
            EditError::UnknownFolder(_) => ("ไม่พบโฟลเดอร์นี้", RETRY),
            EditError::BadFolderName => ("ชื่อโฟลเดอร์ว่างไม่ได้", "พิมพ์ชื่อแล้วกด Enter"),
            EditError::FolderInItself => ("ย้ายโฟลเดอร์เข้าไปในตัวเองไม่ได้", "เลือกโฟลเดอร์ปลายทางอื่น"),
            EditError::TooManyFolders => {
                ("มีโฟลเดอร์ได้ไม่เกิน 20,000 โฟลเดอร์", "นำเข้าเฉพาะโฟลเดอร์ที่ต้องใช้")
            }
            EditError::NoChange => ("คำสั่งนี้ไม่ได้เปลี่ยนอะไร", RETRY),
        };
        Self::logged("EDIT_REJECTED", message, hint, &e)
    }
}
