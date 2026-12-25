//! Preset การส่งออกที่ผู้ใช้บันทึกเอง เก็บในฐานข้อมูลของโปรแกรม และแลกเปลี่ยนเป็นไฟล์ได้

use crate::database::Database;
use crate::preset::{bad, clean_name, free_name, read_limited};
use crate::{Result, StorageError, atomic};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use uuid::Uuid;
use ve_core::export::{ExportOptions, ExportPreset};

pub const EXTENSION: &str = "veout";
const FORMAT: &str = "video-editor-export";
/// รุ่น 2 มีไฟล์เฉพาะเสียง Preset วิดีโอยังเขียนเป็นรุ่น 1 โปรแกรมรุ่นก่อนจึงเปิดได้
const VERSION: u32 = 2;
const TABLE: &str = "export_preset";

#[derive(Serialize)]
struct FileOut<'a> {
    format: &'a str,
    version: u32,
    name: &'a str,
    options: &'a ExportOptions,
}

#[derive(Deserialize)]
struct FileIn {
    name: String,
    options: ExportOptions,
}

fn check(options: &ExportOptions) -> Result<()> {
    options
        .check()
        .then_some(())
        .ok_or_else(|| bad("export options out of range"))
}

fn parse(bytes: &[u8]) -> Result<(String, ExportOptions)> {
    let value: Value = serde_json::from_slice(bytes).map_err(bad)?;
    if value["format"] != FORMAT {
        return Err(bad("not an export preset"));
    }
    let version = value["version"].as_u64().ok_or_else(|| bad("no version"))?;
    if version > u64::from(VERSION) {
        return Err(StorageError::NewerPreset(version));
    }
    let file: FileIn = serde_json::from_value(value).map_err(bad)?;
    let name = clean_name(&file.name).ok_or_else(|| bad("bad name"))?;
    check(&file.options)?;
    Ok((name, file.options))
}

impl Database {
    /// ตามลำดับชื่อ รายการที่อ่านไม่ได้ (เช่นจากรุ่นใหม่กว่า) ถูกข้ามแต่ไม่ถูกลบ
    pub fn export_presets(&self) -> Result<Vec<ExportPreset>> {
        let mut query = self
            .0
            .prepare("SELECT id, name, options FROM export_preset ORDER BY name COLLATE NOCASE")?;
        let rows = query.query_map([], |r| {
            let row: (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
            Ok(row)
        })?;
        let mut presets = Vec::new();
        for row in rows {
            let (id, name, options) = row?;
            let options: Option<ExportOptions> = serde_json::from_str(&options).ok();
            if let (Ok(id), Some(options)) = (Uuid::parse_str(&id), options)
                && options.check()
            {
                let id = Some(id);
                presets.push(ExportPreset { id, name, options });
            }
        }
        Ok(presets)
    }

    pub fn export_preset_by_id(&self, id: Uuid) -> Result<ExportPreset> {
        let found = self.export_presets()?.into_iter();
        let mut found = found.filter(|p| p.id == Some(id));
        found.next().ok_or(StorageError::UnknownPreset(id))
    }

    /// ชื่อที่ใช้จริงมีเลขต่อท้ายถ้าซ้ำ
    pub fn add_export_preset(&self, name: &str, options: &ExportOptions) -> Result<ExportPreset> {
        let name = clean_name(name).ok_or(StorageError::PresetName)?;
        check(options)?;
        let id = Uuid::new_v4();
        let name = free_name(&self.0, TABLE, &name, None)?;
        let text = serde_json::to_string(options).map_err(bad)?;
        self.0.execute(
            "INSERT INTO export_preset (id, name, options) VALUES (?1, ?2, ?3)",
            params![id.to_string(), name, text],
        )?;
        Ok(ExportPreset {
            id: Some(id),
            name,
            options: options.clone(),
        })
    }

    pub fn rename_export_preset(&self, id: Uuid, name: &str) -> Result<()> {
        let name = clean_name(name).ok_or(StorageError::PresetName)?;
        let name = free_name(&self.0, TABLE, &name, Some(id))?;
        let changed = self.0.execute(
            "UPDATE export_preset SET name = ?2 WHERE id = ?1",
            [id.to_string(), name],
        )?;
        if changed == 0 {
            return Err(StorageError::UnknownPreset(id));
        }
        Ok(())
    }

    pub fn delete_export_preset(&self, id: Uuid) -> Result<()> {
        self.0
            .execute("DELETE FROM export_preset WHERE id = ?1", [id.to_string()])?;
        Ok(())
    }

    pub fn import_export_preset(&self, path: &Path) -> Result<ExportPreset> {
        let (name, options) = parse(&read_limited(path)?)?;
        self.add_export_preset(&name, &options)
    }
}

pub fn write_file(path: &Path, name: &str, options: &ExportOptions) -> Result<()> {
    let file = FileOut {
        format: FORMAT,
        version: if options.container.is_sound() {
            VERSION
        } else {
            1
        },
        name,
        options,
    };
    atomic::write(path, &serde_json::to_vec_pretty(&file).map_err(bad)?)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use ve_core::export::builtin_presets;

    #[test]
    fn presets_go_through_the_database_and_files_unchanged() {
        let db = Database::in_memory().unwrap();
        let path = std::env::temp_dir().join(format!("ve-export-{}.veout", Uuid::new_v4()));
        for preset in builtin_presets() {
            let saved = db.add_export_preset(&preset.name, &preset.options).unwrap();
            assert_eq!(saved.options, preset.options);
            write_file(&path, &saved.name, &saved.options).unwrap();
            let file: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            let sound = preset.options.container.is_sound();
            assert_eq!(file["version"], if sound { 2 } else { 1 });
            let back = db.import_export_preset(&path).unwrap();
            assert_eq!(back.options, preset.options);
            assert_eq!(back.name, format!("{} (2)", preset.name));
            db.rename_export_preset(back.id.unwrap(), "งาน").unwrap();
            let found = db.export_preset_by_id(back.id.unwrap()).unwrap();
            assert_eq!(
                (found.name.as_str(), &found.options),
                ("งาน", &preset.options)
            );
            db.delete_export_preset(back.id.unwrap()).unwrap();
        }
        std::fs::remove_file(&path).unwrap();
        assert_eq!(db.export_presets().unwrap().len(), builtin_presets().len());
        let nobody = Uuid::new_v4();
        assert!(matches!(
            db.rename_export_preset(nobody, "x"),
            Err(StorageError::UnknownPreset(_))
        ));
        assert!(
            db.add_export_preset(" ", &ExportOptions::default())
                .is_err()
        );
    }

    #[test]
    fn broken_files_are_refused() {
        let good = serde_json::to_string(&FileOut {
            format: FORMAT,
            version: 1,
            name: "a",
            options: &ExportOptions::default(),
        })
        .unwrap();
        assert!(parse(good.as_bytes()).is_ok());
        for end in 0..good.len() {
            assert!(parse(&good.as_bytes()[..end]).is_err(), "{end}");
        }
        for (from, to) in [
            (FORMAT, "video-editor-effects"),
            ("\"H.264\"", "\"H.999\""),
            ("\"keyframeMs\":2000", "\"keyframeMs\":0"),
            ("\"shortSide\":null", "\"shortSide\":99999"),
            ("\"audioKbps\":192", "\"audioKbps\":-1"),
            ("\"name\":\"a\"", "\"name\":\"\""),
        ] {
            let broken = good.replacen(from, to, 1);
            assert_ne!(broken, good, "{from}");
            let result = parse(broken.as_bytes());
            assert!(matches!(result, Err(StorageError::BadPreset(_))), "{to}");
        }
        let newer = good.replacen("\"version\":1", "\"version\":3", 1);
        assert!(matches!(
            parse(newer.as_bytes()),
            Err(StorageError::NewerPreset(3))
        ));
    }
}
