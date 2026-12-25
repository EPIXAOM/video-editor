//! แบบข้อความที่ผู้ใช้บันทึกเอง เก็บในฐานข้อมูลของโปรแกรม ใช้ได้ทุกโปรเจกต์

use crate::database::Database;
use crate::preset::{bad, clean_name, free_name};
use crate::{Result, StorageError};
use rusqlite::params;
use uuid::Uuid;
use ve_core::text::TitlePreset;

const TABLE: &str = "text_preset";

impl Database {
    /// ตามลำดับชื่อ รายการที่อ่านไม่ได้ (เช่นจากรุ่นใหม่กว่า) ถูกข้ามแต่ไม่ถูกลบ
    pub fn text_presets(&self) -> Result<Vec<(Uuid, TitlePreset)>> {
        let mut query = self
            .0
            .prepare("SELECT id, name, title FROM text_preset ORDER BY name COLLATE NOCASE")?;
        let rows = query.query_map([], |r| {
            let row: (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
            Ok(row)
        })?;
        let mut presets = Vec::new();
        for row in rows {
            let (id, name, title) = row?;
            let title: Option<TitlePreset> = serde_json::from_str(&title).ok();
            if let (Ok(id), Some(title)) = (Uuid::parse_str(&id), title)
                && title.check()
            {
                presets.push((id, TitlePreset { name, ..title }));
            }
        }
        Ok(presets)
    }

    /// คืนชื่อที่ใช้จริง ซึ่งมีเลขต่อท้ายถ้าซ้ำ
    pub fn add_text_preset(&self, title: &TitlePreset) -> Result<String> {
        let name = clean_name(&title.name).ok_or(StorageError::PresetName)?;
        if !title.check() {
            return Err(bad("title"));
        }
        let name = free_name(&self.0, TABLE, &name, None)?;
        let text = serde_json::to_string(title).map_err(bad)?;
        self.0.execute(
            "INSERT INTO text_preset (id, name, title) VALUES (?1, ?2, ?3)",
            params![Uuid::new_v4().to_string(), name, text],
        )?;
        Ok(name)
    }

    pub fn rename_text_preset(&self, id: Uuid, name: &str) -> Result<()> {
        let name = clean_name(name).ok_or(StorageError::PresetName)?;
        let name = free_name(&self.0, TABLE, &name, Some(id))?;
        let changed = self.0.execute(
            "UPDATE text_preset SET name = ?2 WHERE id = ?1",
            [id.to_string(), name],
        )?;
        if changed == 0 {
            return Err(StorageError::UnknownPreset(id));
        }
        Ok(())
    }

    pub fn delete_text_preset(&self, id: Uuid) -> Result<()> {
        self.0
            .execute("DELETE FROM text_preset WHERE id = ?1", [id.to_string()])?;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use ve_core::text::title_presets;

    #[test]
    fn titles_keep_every_value() {
        let db = Database::in_memory().unwrap();
        let mut title = title_presets().swap_remove(1);
        title.name = " ของฉัน ".into();
        assert_eq!(db.add_text_preset(&title).unwrap(), "ของฉัน");
        assert_eq!(db.add_text_preset(&title).unwrap(), "ของฉัน (2)");
        let saved = db.text_presets().unwrap();
        assert_eq!(saved.len(), 2);
        assert_eq!((&saved[0].1.text, saved[0].1.y), (&title.text, title.y));
        db.rename_text_preset(saved[1].0, "ชื่อรายการ").unwrap();
        db.delete_text_preset(saved[0].0).unwrap();
        assert_eq!(db.text_presets().unwrap()[0].1.name, "ชื่อรายการ");
        assert!(db.rename_text_preset(saved[0].0, "x").is_err());
        title.width = 0;
        assert!(matches!(
            db.add_text_preset(&title),
            Err(StorageError::BadPreset(_))
        ));
    }
}
