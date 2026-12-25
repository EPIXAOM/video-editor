//! Preset ของ Effect และการเคลื่อนไหว: เก็บในฐานข้อมูลของโปรแกรม และแลกเปลี่ยนเป็นไฟล์ได้
//!
//! ไฟล์มาจากที่ใดก็ได้ จึงตรวจทุกค่าก่อนรับ และบอกสาเหตุแยกกันระหว่างไฟล์เสียกับไฟล์จากรุ่นใหม่กว่า

use crate::database::Database;
use crate::{Result, StorageError, atomic, io_at};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::io::Read;
use std::path::Path;
use ts_rs::TS;
use uuid::Uuid;
use ve_core::effect::Effect;
use ve_core::motion::{Motion, keys_ok};

pub const EXTENSION: &str = "vefx";
const FORMAT: &str = "video-editor-effects";
/// รุ่น 2 มีการเคลื่อนไหวของภาพ ไฟล์ที่มีแต่ Effect ยังเขียนเป็นรุ่น 1 ให้โปรแกรมรุ่นก่อนเปิดได้
const VERSION: u32 = 2;
/// Preset จริงมีขนาดไม่กี่กิโลไบต์ ไฟล์ที่ใหญ่กว่านี้ไม่ใช่ Preset
const MAX_BYTES: u64 = 4 * 1024 * 1024;
const MAX_EFFECTS: usize = 64;
pub const MAX_NAME: usize = 60;

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct EffectPreset {
    #[ts(type = "string")]
    pub id: Uuid,
    pub name: String,
    /// ตามลำดับที่ทำงาน พร้อมทุกค่าและ Keyframe
    pub effects: Vec<Effect>,
    /// ไม่มีใน Preset ที่บันทึกก่อนรองรับการเคลื่อนไหว
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub motion: Option<Motion>,
}

#[derive(Serialize)]
struct FileOut<'a> {
    format: &'a str,
    version: u32,
    name: &'a str,
    effects: &'a [Effect],
    #[serde(skip_serializing_if = "Option::is_none")]
    motion: Option<&'a Motion>,
}

#[derive(Deserialize)]
struct FileIn {
    name: String,
    effects: Vec<Effect>,
    #[serde(default)]
    motion: Option<Motion>,
}

pub(crate) fn bad(reason: impl ToString) -> StorageError {
    StorageError::BadPreset(reason.to_string())
}

fn moves(motion: Option<&Motion>) -> bool {
    motion.is_some_and(|m| !m.params.is_empty())
}

fn check(effects: &[Effect], motion: Option<&Motion>) -> Result<()> {
    if !motion.is_none_or(Motion::check) {
        return Err(bad("the motion has values out of range"));
    }
    if (effects.is_empty() && !moves(motion)) || effects.len() > MAX_EFFECTS {
        return Err(bad(format!("{} effects", effects.len())));
    }
    let mut ids = HashSet::new();
    let wrong = |e: &&Effect| !e.check() || !e.params.values().all(keys_ok) || !ids.insert(e.id);
    match effects.iter().find(wrong) {
        Some(e) => Err(bad(format!("{:?} has values out of range", e.kind))),
        None => Ok(()),
    }
}

/// ตัดช่องว่างหัวท้าย คืน None ถ้าว่าง ยาวเกิน หรือมีอักขระควบคุม
pub(crate) fn clean_name(name: &str) -> Option<String> {
    let name = name.trim();
    let ok = (1..=MAX_NAME).contains(&name.chars().count()) && !name.chars().any(char::is_control);
    ok.then(|| name.to_owned())
}

pub fn write_file(path: &Path, preset: &EffectPreset) -> Result<()> {
    let file = FileOut {
        format: FORMAT,
        version: if moves(preset.motion.as_ref()) {
            VERSION
        } else {
            1
        },
        name: &preset.name,
        effects: &preset.effects,
        motion: preset.motion.as_ref(),
    };
    atomic::write(path, &serde_json::to_vec_pretty(&file).map_err(bad)?)
}

/// อ่านไฟล์ Preset ที่มาจากที่ใดก็ได้ โดยไม่รับไฟล์ใหญ่ผิดปกติ
pub(crate) fn read_limited(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(io_at(path))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(bad("file is too large"));
    }
    Ok(bytes)
}

/// ตรวจไฟล์ คืนเนื้อหาที่ใช้ได้
fn parse(bytes: &[u8]) -> Result<FileIn> {
    let value: Value = serde_json::from_slice(bytes).map_err(bad)?;
    if value["format"] != FORMAT {
        return Err(bad("not an effect preset"));
    }
    let version = value["version"].as_u64().ok_or_else(|| bad("no version"))?;
    if version > u64::from(VERSION) {
        return Err(StorageError::NewerPreset(version));
    }
    let mut file: FileIn = serde_json::from_value(value).map_err(bad)?;
    file.name = clean_name(&file.name).ok_or_else(|| bad("bad name"))?;
    check(&file.effects, file.motion.as_ref())?;
    Ok(file)
}

/// ชื่อที่ยังไม่มีใครใช้ใน `table` เติม (2), (3) ต่อท้ายเมื่อซ้ำ
pub(crate) fn free_name(
    db: &Connection,
    table: &'static str,
    wanted: &str,
    except: Option<Uuid>,
) -> Result<String> {
    let mut query = db.prepare(&format!("SELECT id, name FROM {table}"))?;
    let rows = query.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut used = HashSet::new();
    for row in rows {
        let (id, name) = row?;
        if except.is_none_or(|e| e.to_string() != id) {
            used.insert(name.to_lowercase());
        }
    }
    let mut name = wanted.to_owned();
    let mut n = 2;
    while used.contains(&name.to_lowercase()) {
        let suffix = format!(" ({n})");
        let keep = MAX_NAME - suffix.chars().count();
        name = wanted.chars().take(keep).collect::<String>() + &suffix;
        n += 1;
    }
    Ok(name)
}

const TABLE: &str = "effect_preset";

impl Database {
    /// ตามลำดับชื่อ รายการที่อ่านไม่ได้ (เช่นจากรุ่นใหม่กว่า) ถูกข้ามแต่ไม่ถูกลบ
    pub fn presets(&self) -> Result<Vec<EffectPreset>> {
        let mut query = self.0.prepare(
            "SELECT id, name, effects, motion FROM effect_preset ORDER BY name COLLATE NOCASE",
        )?;
        let rows = query.query_map([], |r| {
            let row: (String, String, String, Option<String>) =
                (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
            Ok(row)
        })?;
        let mut presets = Vec::new();
        for row in rows {
            let (id, name, effects, motion) = row?;
            let motion: Option<Option<Motion>> =
                motion.map(|m| serde_json::from_str(&m)).transpose().ok();
            let effects: Option<Vec<Effect>> = serde_json::from_str(&effects).ok();
            if let (Ok(id), Some(effects), Some(motion)) = (Uuid::parse_str(&id), effects, motion)
                && check(&effects, motion.as_ref()).is_ok()
            {
                presets.push(EffectPreset {
                    id,
                    name,
                    effects,
                    motion,
                });
            }
        }
        Ok(presets)
    }

    fn preset(&self, id: Uuid) -> Result<EffectPreset> {
        let found = self.presets()?.into_iter().find(|p| p.id == id);
        found.ok_or(StorageError::UnknownPreset(id))
    }

    pub fn add_preset(
        &self,
        name: &str,
        effects: &[Effect],
        motion: Option<&Motion>,
    ) -> Result<EffectPreset> {
        let name = clean_name(name).ok_or(StorageError::PresetName)?;
        check(effects, motion)?;
        let preset = EffectPreset {
            id: Uuid::new_v4(),
            name: free_name(&self.0, TABLE, &name, None)?,
            effects: effects.to_vec(),
            motion: motion.cloned(),
        };
        let text = serde_json::to_string(&preset.effects).map_err(bad)?;
        let motion = motion.map(serde_json::to_string).transpose().map_err(bad)?;
        self.0.execute(
            "INSERT INTO effect_preset (id, name, effects, motion) VALUES (?1, ?2, ?3, ?4)",
            params![preset.id.to_string(), preset.name, text, motion],
        )?;
        Ok(preset)
    }

    pub fn rename_preset(&self, id: Uuid, name: &str) -> Result<()> {
        let name = clean_name(name).ok_or(StorageError::PresetName)?;
        let name = free_name(&self.0, TABLE, &name, Some(id))?;
        let changed = self.0.execute(
            "UPDATE effect_preset SET name = ?2 WHERE id = ?1",
            [id.to_string(), name],
        )?;
        if changed == 0 {
            return Err(StorageError::UnknownPreset(id));
        }
        Ok(())
    }

    pub fn duplicate_preset(&self, id: Uuid) -> Result<EffectPreset> {
        let preset = self.preset(id)?;
        self.add_preset(&preset.name, &preset.effects, preset.motion.as_ref())
    }

    pub fn delete_preset(&self, id: Uuid) -> Result<()> {
        self.0
            .execute("DELETE FROM effect_preset WHERE id = ?1", [id.to_string()])?;
        Ok(())
    }

    pub fn export_preset(&self, id: Uuid, path: &Path) -> Result<()> {
        write_file(path, &self.preset(id)?)
    }

    pub fn import_preset(&self, path: &Path) -> Result<EffectPreset> {
        let file = parse(&read_limited(path)?)?;
        self.add_preset(&file.name, &file.effects, file.motion.as_ref())
    }

    pub fn preset_name(&self, id: Uuid) -> Result<String> {
        Ok(self.preset(id)?.name)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use ve_core::effect::EffectKind;
    use ve_core::transform::Param;

    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("ve-preset-{}", Uuid::new_v4()));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn effects() -> Vec<Effect> {
        let mut blur = Effect::new(EffectKind::Blur);
        blur.enabled = false;
        let (radius, _) = blur.param_mut("radius").unwrap();
        *radius = Param::new(12.5);
        radius.toggle_at(3);
        radius.toggle_at(40);
        radius.set_at(40, 80.0);
        let mut grade = Effect::new(EffectKind::Grade);
        let bend = vec![[0.0, 0.0], [0.5, 0.7], [1.0, 1.0]];
        grade.curves.insert("master".into(), bend);
        vec![blur, Effect::new(EffectKind::Glow), grade]
    }

    #[test]
    fn presets_keep_every_value_through_the_database_and_files() {
        let db = Database::in_memory().unwrap();
        let effects = effects();
        let first = db.add_preset("  ฝัน  ", &effects, None).unwrap();
        assert_eq!((first.name.as_str(), &first.effects), ("ฝัน", &effects));
        assert_eq!(db.presets().unwrap(), std::slice::from_ref(&first));

        let copy = db.duplicate_preset(first.id).unwrap();
        assert_eq!(copy.name, "ฝัน (2)");
        db.rename_preset(copy.id, "ฝัน").unwrap();
        assert_eq!(db.preset_name(copy.id).unwrap(), "ฝัน (2)");
        db.rename_preset(copy.id, "คมชัด").unwrap();

        let dir = Folder::new();
        let path = dir.0.join("ฝัน.vefx");
        db.export_preset(first.id, &path).unwrap();
        db.delete_preset(first.id).unwrap();
        let back = db.import_preset(&path).unwrap();
        assert_eq!((back.name.as_str(), &back.effects), ("ฝัน", &effects));
        assert_eq!(db.presets().unwrap().len(), 2);

        assert!(matches!(
            db.add_preset(" ", &effects, None),
            Err(StorageError::PresetName)
        ));
        assert!(matches!(
            db.rename_preset(first.id, "x"),
            Err(StorageError::UnknownPreset(_))
        ));
    }

    fn motion() -> Motion {
        let mut scale = Param::new(100.0);
        scale.toggle_at(0);
        scale.toggle_at(30);
        scale.set_at(30, 150.0);
        Motion {
            width: 1920,
            height: 1080,
            frame_rate: ve_core::media::FrameRate { num: 30, den: 1 },
            duration: 60,
            params: [(ve_core::transform::ParamKind::Scale, scale)].into(),
        }
    }

    #[test]
    fn a_motion_is_kept_with_or_without_effects() {
        let db = Database::in_memory().unwrap();
        let dir = Folder::new();
        let path = dir.0.join("ซูม.vefx");
        let motion = motion();
        for effects in [vec![], effects()] {
            let first = db.add_preset("ซูม", &effects, Some(&motion)).unwrap();
            db.export_preset(first.id, &path).unwrap();
            let copy = db.duplicate_preset(first.id).unwrap();
            db.delete_preset(first.id).unwrap();
            let back = db.import_preset(&path).unwrap();
            for p in [&copy, &back] {
                assert_eq!((&p.effects, p.motion.as_ref()), (&effects, Some(&motion)));
            }
            // โปรแกรมรุ่นก่อนต้องบอกว่าไฟล์ใหม่เกินไป ไม่ใช่ทิ้งการเคลื่อนไหวเงียบ ๆ
            let text = std::fs::read_to_string(&path).unwrap();
            assert!(text.contains("\"version\": 2"));
            for (from, to) in [
                ("150.0", "1500.0"),
                ("\"duration\": 60", "\"duration\": 0"),
                ("\"num\": 30", "\"num\": 0"),
                ("\"frame\": 30", "\"frame\": 9000000000000000000"),
                ("\"scale\"", "\"size\""),
            ] {
                let broken = text.replacen(from, to, 1);
                assert_ne!(broken, text, "{from}");
                assert!(parse(broken.as_bytes()).is_err(), "{to}");
            }
        }
        // มีแต่ Effect ยังเปิดได้ในรุ่นก่อน และคลิปที่ไม่มีอะไรเลยเก็บไม่ได้
        let still = Motion {
            params: Default::default(),
            ..motion
        };
        let plain = db.add_preset("เบลอ", &effects(), Some(&still)).unwrap();
        db.export_preset(plain.id, &path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"version\": 1"));
        assert!(db.add_preset("ว่าง", &[], Some(&still)).is_err());
    }

    /// ไฟล์เสียทุกแบบต้องได้ข้อผิดพลาด ไม่ล่ม และไม่เพิ่มอะไรลงฐานข้อมูล
    #[test]
    fn broken_files_are_refused() {
        let db = Database::in_memory().unwrap();
        let dir = Folder::new();
        let path = dir.0.join("a.vefx");
        let preset = db.add_preset("a", &effects(), None).unwrap();
        db.export_preset(preset.id, &path).unwrap();
        let good = std::fs::read(&path).unwrap();
        // ตัดไฟล์ทุกความยาว
        for end in 0..good.len() {
            assert!(parse(&good[..end]).is_err(), "{end}");
        }
        let text = String::from_utf8(good).unwrap();
        for (from, to) in [
            ("\"blur\"", "\"laser\""),
            ("80.0", "8000.0"),
            ("\"radius\"", "\"nope\""),
            ("video-editor-effects", "something"),
            ("\"version\": 1", "\"version\": \"1\""),
            ("\"name\": \"a\"", "\"name\": \"\""),
            ("80.0", "null"),
            ("0.7", "7.0"),
            ("\"master\"", "\"unknown\""),
        ] {
            let broken = text.replacen(from, to, 1);
            assert_ne!(broken, text, "{from}");
            let result = parse(broken.as_bytes());
            assert!(matches!(result, Err(StorageError::BadPreset(_))), "{to}");
        }
        for junk in [&b""[..], b"[]", b"null", &[0xff; 64], b"{\"format\":1}"] {
            std::fs::write(&path, junk).unwrap();
            assert!(matches!(
                db.import_preset(&path),
                Err(StorageError::BadPreset(_))
            ));
        }
        let newer = text.replacen("\"version\": 1", "\"version\": 3", 1);
        assert!(matches!(
            parse(newer.as_bytes()),
            Err(StorageError::NewerPreset(3))
        ));
        assert_eq!(db.presets().unwrap().len(), 1);
    }
}
