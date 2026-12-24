//! ชุด Filter เสียงที่ผู้ใช้บันทึกเอง เก็บในฐานข้อมูลของโปรแกรม ใช้ได้ทุกโปรเจกต์

use crate::database::Database;
use crate::preset::{bad, clean_name, free_name};
use crate::{Result, StorageError};
use rusqlite::params;
use serde::Serialize;
use ts_rs::TS;
use uuid::Uuid;
use ve_core::audio::{Filter, filters_ok};

const TABLE: &str = "audio_preset";

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct AudioPreset {
    #[ts(type = "string")]
    pub id: Uuid,
    pub name: String,
    /// ตามลำดับที่ทำงาน
    pub filters: Vec<Filter>,
}

impl Database {
    /// ตามลำดับชื่อ รายการที่อ่านไม่ได้ (เช่นจากรุ่นใหม่กว่า) ถูกข้ามแต่ไม่ถูกลบ
    pub fn audio_presets(&self) -> Result<Vec<AudioPreset>> {
        let mut query = self
            .0
            .prepare("SELECT id, name, filters FROM audio_preset ORDER BY name COLLATE NOCASE")?;
        let rows = query.query_map([], |r| {
            let row: (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
            Ok(row)
        })?;
        let mut presets = Vec::new();
        for row in rows {
            let (id, name, filters) = row?;
            let filters: Option<Vec<Filter>> = serde_json::from_str(&filters).ok();
            if let (Ok(id), Some(filters)) = (Uuid::parse_str(&id), filters)
                && filters_ok(&filters)
            {
                presets.push(AudioPreset { id, name, filters });
            }
        }
        Ok(presets)
    }

    pub fn add_audio_preset(&self, name: &str, filters: &[Filter]) -> Result<AudioPreset> {
        let name = clean_name(name).ok_or(StorageError::PresetName)?;
        if filters.is_empty() || !filters_ok(filters) {
            return Err(bad(format!("{} filters", filters.len())));
        }
        let preset = AudioPreset {
            id: Uuid::new_v4(),
            name: free_name(&self.0, TABLE, &name, None)?,
            filters: filters.to_vec(),
        };
        let text = serde_json::to_string(&preset.filters).map_err(bad)?;
        self.0.execute(
            "INSERT INTO audio_preset (id, name, filters) VALUES (?1, ?2, ?3)",
            params![preset.id.to_string(), preset.name, text],
        )?;
        Ok(preset)
    }

    pub fn rename_audio_preset(&self, id: Uuid, name: &str) -> Result<()> {
        let name = clean_name(name).ok_or(StorageError::PresetName)?;
        let name = free_name(&self.0, TABLE, &name, Some(id))?;
        let changed = self.0.execute(
            "UPDATE audio_preset SET name = ?2 WHERE id = ?1",
            [id.to_string(), name],
        )?;
        if changed == 0 {
            return Err(StorageError::UnknownPreset(id));
        }
        Ok(())
    }

    pub fn delete_audio_preset(&self, id: Uuid) -> Result<()> {
        self.0
            .execute("DELETE FROM audio_preset WHERE id = ?1", [id.to_string()])?;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use ve_core::audio::chain_presets;

    #[test]
    fn sound_presets_keep_every_value() {
        let db = Database::in_memory().unwrap();
        let filters = chain_presets().swap_remove(0).filters;
        let first = db.add_audio_preset(" เสียงของฉัน ", &filters).unwrap();
        let second = db.add_audio_preset("เสียงของฉัน", &filters).unwrap();
        assert_eq!(
            (&*first.name, &*second.name),
            ("เสียงของฉัน", "เสียงของฉัน (2)")
        );
        assert_eq!(db.audio_presets().unwrap(), [first.clone(), second.clone()]);
        assert_eq!(first.filters, filters);
        db.rename_audio_preset(second.id, "ห้องอัด").unwrap();
        db.delete_audio_preset(first.id).unwrap();
        assert_eq!(db.audio_presets().unwrap()[0].name, "ห้องอัด");
        assert!(matches!(
            db.add_audio_preset("x", &[]),
            Err(StorageError::BadPreset(_))
        ));
        assert!(matches!(
            db.rename_audio_preset(first.id, "x"),
            Err(StorageError::UnknownPreset(_))
        ));
        // ชื่อเดียวกับ Preset ของ Effect ไม่ถือว่าซ้ำ
        assert!(db.presets().unwrap().is_empty());
    }
}
