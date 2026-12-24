//! Preset ของ Effect: เก็บในฐานข้อมูลของโปรแกรม และแลกเปลี่ยนเป็นไฟล์ได้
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

pub const EXTENSION: &str = "vefx";
const FORMAT: &str = "video-editor-effects";
const VERSION: u32 = 1;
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
}

#[derive(Serialize)]
struct FileOut<'a> {
    format: &'a str,
    version: u32,
    name: &'a str,
    effects: &'a [Effect],
}

#[derive(Deserialize)]
struct FileIn {
    name: String,
    effects: Vec<Effect>,
}

pub(crate) fn bad(reason: impl ToString) -> StorageError {
    StorageError::BadPreset(reason.to_string())
}

fn check(effects: &[Effect]) -> Result<()> {
    if effects.is_empty() || effects.len() > MAX_EFFECTS {
        return Err(bad(format!("{} effects", effects.len())));
    }
    let mut ids = HashSet::new();
    match effects.iter().find(|e| !e.check() || !ids.insert(e.id)) {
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
        version: VERSION,
        name: &preset.name,
        effects: &preset.effects,
    };
    atomic::write(path, &serde_json::to_vec_pretty(&file).map_err(bad)?)
}

/// อ่านและตรวจไฟล์ คืนชื่อและ Effect
pub fn read_file(path: &Path) -> Result<(String, Vec<Effect>)> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .map_err(io_at(path))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(bad("file is too large"));
    }
    parse(&bytes)
}

fn parse(bytes: &[u8]) -> Result<(String, Vec<Effect>)> {
    let value: Value = serde_json::from_slice(bytes).map_err(bad)?;
    if value["format"] != FORMAT {
        return Err(bad("not an effect preset"));
    }
    let version = value["version"].as_u64().ok_or_else(|| bad("no version"))?;
    if version > u64::from(VERSION) {
        return Err(StorageError::NewerPreset(version));
    }
    let file: FileIn = serde_json::from_value(value).map_err(bad)?;
    let name = clean_name(&file.name).ok_or_else(|| bad("bad name"))?;
    check(&file.effects)?;
    Ok((name, file.effects))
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
        let mut query = self
            .0
            .prepare("SELECT id, name, effects FROM effect_preset ORDER BY name COLLATE NOCASE")?;
        let rows = query.query_map([], |r| {
            let row: (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
            Ok(row)
        })?;
        let mut presets = Vec::new();
        for row in rows {
            let (id, name, effects) = row?;
            let effects: Option<Vec<Effect>> = serde_json::from_str(&effects).ok();
            if let (Ok(id), Some(effects)) = (Uuid::parse_str(&id), effects)
                && check(&effects).is_ok()
            {
                presets.push(EffectPreset { id, name, effects });
            }
        }
        Ok(presets)
    }

    fn preset(&self, id: Uuid) -> Result<EffectPreset> {
        let found = self.presets()?.into_iter().find(|p| p.id == id);
        found.ok_or(StorageError::UnknownPreset(id))
    }

    pub fn add_preset(&self, name: &str, effects: &[Effect]) -> Result<EffectPreset> {
        let name = clean_name(name).ok_or(StorageError::PresetName)?;
        check(effects)?;
        let preset = EffectPreset {
            id: Uuid::new_v4(),
            name: free_name(&self.0, TABLE, &name, None)?,
            effects: effects.to_vec(),
        };
        let text = serde_json::to_string(&preset.effects).map_err(bad)?;
        self.0.execute(
            "INSERT INTO effect_preset (id, name, effects) VALUES (?1, ?2, ?3)",
            params![preset.id.to_string(), preset.name, text],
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
        self.add_preset(&preset.name, &preset.effects)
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
        let (name, effects) = read_file(path)?;
        self.add_preset(&name, &effects)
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
        let first = db.add_preset("  ฝัน  ", &effects).unwrap();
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
            db.add_preset(" ", &effects),
            Err(StorageError::PresetName)
        ));
        assert!(matches!(
            db.rename_preset(first.id, "x"),
            Err(StorageError::UnknownPreset(_))
        ));
    }

    /// ไฟล์เสียทุกแบบต้องได้ข้อผิดพลาด ไม่ล่ม และไม่เพิ่มอะไรลงฐานข้อมูล
    #[test]
    fn broken_files_are_refused() {
        let db = Database::in_memory().unwrap();
        let dir = Folder::new();
        let path = dir.0.join("a.vefx");
        let preset = db.add_preset("a", &effects()).unwrap();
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
        let newer = text.replacen("\"version\": 1", "\"version\": 2", 1);
        assert!(matches!(
            parse(newer.as_bytes()),
            Err(StorageError::NewerPreset(2))
        ));
        assert_eq!(db.presets().unwrap().len(), 1);
    }
}
