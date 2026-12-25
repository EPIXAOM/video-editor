use crate::{Result, StorageError};
use rusqlite::{Connection, params};
use std::path::{Path, PathBuf};
use uuid::Uuid;
use ve_core::media::MediaRef;

const MAX_RECENT: u32 = 12;
const MAX_KNOWN: usize = 500;
const KNOWN: &str = "knownProjects";

/// ข้อมูลระดับโปรแกรม ไม่เกี่ยวกับ Project ใด Project หนึ่ง
pub struct Database(pub(crate) Connection);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentProject {
    pub path: PathBuf,
    pub opened_at_ms: i64,
}

/// ข้อมูลของไฟล์ใน Smart Bin ที่จำไว้ ใช้ได้ถ้าขนาดและเวลาแก้ไขยังตรงกับไฟล์จริง
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BinFile {
    /// ตำแหน่งไฟล์เป็นตัวพิมพ์เล็ก
    pub key: String,
    pub modified_ms: i64,
    pub media: MediaRef,
}

impl Database {
    pub fn open(path: &Path) -> Result<Self> {
        Self::prepare(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(db: Connection) -> Result<Self> {
        let version: u32 = db.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version < 1 {
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE recent (path TEXT PRIMARY KEY COLLATE NOCASE, opened_at INTEGER NOT NULL);
                 PRAGMA user_version = 1;
                 COMMIT;",
            )?;
        }
        if version < 2 {
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE bin (id TEXT PRIMARY KEY, path TEXT NOT NULL);
                 CREATE TABLE bin_file (
                   bin_id TEXT NOT NULL, key TEXT NOT NULL,
                   modified INTEGER NOT NULL, media TEXT NOT NULL,
                   PRIMARY KEY (bin_id, key)
                 ) WITHOUT ROWID;
                 PRAGMA user_version = 2;
                 COMMIT;",
            )?;
        }
        if version < 3 {
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                 PRAGMA user_version = 3;
                 COMMIT;",
            )?;
        }
        if version < 4 {
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE effect_preset (id TEXT PRIMARY KEY, name TEXT NOT NULL, effects TEXT NOT NULL);
                 PRAGMA user_version = 4;
                 COMMIT;",
            )?;
        }
        if version < 5 {
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE audio_preset (id TEXT PRIMARY KEY, name TEXT NOT NULL, filters TEXT NOT NULL);
                 PRAGMA user_version = 5;
                 COMMIT;",
            )?;
        }
        if version < 6 {
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE text_preset (id TEXT PRIMARY KEY, name TEXT NOT NULL, title TEXT NOT NULL);
                 PRAGMA user_version = 6;
                 COMMIT;",
            )?;
        }
        if version < 7 {
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE export_preset (id TEXT PRIMARY KEY, name TEXT NOT NULL, options TEXT NOT NULL);
                 PRAGMA user_version = 7;
                 COMMIT;",
            )?;
        }
        if version < 8 {
            db.execute_batch(
                "BEGIN;
                 ALTER TABLE effect_preset ADD COLUMN motion TEXT;
                 PRAGMA user_version = 8;
                 COMMIT;",
            )?;
        }
        Ok(Self(db))
    }

    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        let mut query = self.0.prepare("SELECT value FROM setting WHERE key = ?1")?;
        let mut rows = query.query([key])?;
        Ok(rows.next()?.map(|r| r.get(0)).transpose()?)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO setting VALUES (?1, ?2)",
            [key, value],
        )?;
        Ok(())
    }

    /// ตามลำดับที่เพิ่ม
    pub fn bins(&self) -> Result<Vec<(Uuid, PathBuf)>> {
        let mut query = self.0.prepare("SELECT id, path FROM bin ORDER BY rowid")?;
        let rows = query.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut bins = Vec::new();
        for row in rows {
            let (id, path) = row?;
            if let Ok(id) = Uuid::parse_str(&id) {
                bins.push((id, path.into()));
            }
        }
        Ok(bins)
    }

    pub fn add_bin(&self, id: Uuid, path: &Path) -> Result<()> {
        self.0.execute(
            "INSERT INTO bin (id, path) VALUES (?1, ?2)",
            [id.to_string(), path.to_string_lossy().into_owned()],
        )?;
        Ok(())
    }

    pub fn remove_bin(&self, id: Uuid) -> Result<()> {
        let id = id.to_string();
        let change = self.0.unchecked_transaction()?;
        change.execute("DELETE FROM bin_file WHERE bin_id = ?1", [&id])?;
        change.execute("DELETE FROM bin WHERE id = ?1", [&id])?;
        Ok(change.commit()?)
    }

    pub fn bin_files(&self, bin: Uuid) -> Result<Vec<BinFile>> {
        let mut query = self
            .0
            .prepare("SELECT key, modified, media FROM bin_file WHERE bin_id = ?1")?;
        let rows = query.query_map([bin.to_string()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?))
        })?;
        let mut files = Vec::new();
        for row in rows {
            let (key, modified_ms, media) = row?;
            // ข้อมูลจากเวอร์ชันอื่นที่อ่านไม่ได้ จะถูกอ่านจากไฟล์จริงใหม่
            // รวมถึงข้อมูลที่ยังไม่รู้จำนวนแทร็กเสียง
            let media = serde_json::from_str::<MediaRef>(&media).ok();
            if let Some(media) = media.filter(|m| !m.info.sounds_unknown()) {
                files.push(BinFile {
                    key,
                    modified_ms,
                    media,
                });
            }
        }
        Ok(files)
    }

    pub fn remember_bin_files(&self, bin: Uuid, files: &[BinFile]) -> Result<()> {
        let bin = bin.to_string();
        let change = self.0.unchecked_transaction()?;
        for file in files {
            let media = serde_json::to_string(&file.media)
                .map_err(|e| StorageError::Corrupted(e.to_string()))?;
            change.execute(
                "INSERT OR REPLACE INTO bin_file VALUES (?1, ?2, ?3, ?4)",
                params![bin, file.key, file.modified_ms, media],
            )?;
        }
        Ok(change.commit()?)
    }

    pub fn forget_bin_files(&self, bin: Uuid, keys: &[String]) -> Result<()> {
        let bin = bin.to_string();
        let change = self.0.unchecked_transaction()?;
        for key in keys {
            change.execute(
                "DELETE FROM bin_file WHERE bin_id = ?1 AND key = ?2",
                [&bin, key],
            )?;
        }
        Ok(change.commit()?)
    }

    pub fn add_recent(&self, path: &Path, now_ms: i64) -> Result<()> {
        self.0.execute(
            "INSERT INTO recent VALUES (?1, ?2)
             ON CONFLICT(path) DO UPDATE SET opened_at = ?2",
            params![path.to_string_lossy(), now_ms],
        )?;
        self.0.execute(
            "DELETE FROM recent WHERE path NOT IN
             (SELECT path FROM recent ORDER BY opened_at DESC LIMIT ?1)",
            [MAX_RECENT],
        )?;
        self.remember_project(path)
    }

    /// จำไว้นานกว่ารายการล่าสุด ใช้หาว่าไฟล์ที่โปรแกรมสร้างเป็นของโปรเจกต์ไหน
    fn remember_project(&self, path: &Path) -> Result<()> {
        let path = path.to_string_lossy().into_owned();
        let mut all = self.remembered()?;
        all.retain(|p| p.to_lowercase() != path.to_lowercase());
        all.insert(0, path);
        all.truncate(MAX_KNOWN);
        let text = serde_json::Value::from(all).to_string();
        self.set_setting(KNOWN, &text)
    }

    fn remembered(&self) -> Result<Vec<String>> {
        let saved = self.setting(KNOWN)?;
        let parsed = saved.and_then(|text| serde_json::from_str(&text).ok());
        Ok(parsed.unwrap_or_default())
    }

    /// ทุกโปรเจกต์ที่เคยเปิดหรือบันทึก รวมที่ย้ายหรือลบไปแล้ว
    pub fn known_projects(&self) -> Result<Vec<PathBuf>> {
        let known = self.remembered()?.into_iter().map(PathBuf::from);
        // รายการล่าสุดของรุ่นก่อนหน้ายังไม่ได้จำไว้ที่นี่
        Ok(known
            .chain(self.recent()?.into_iter().map(|r| r.path))
            .collect())
    }

    pub fn remove_recent(&self, path: &Path) -> Result<()> {
        self.0.execute(
            "DELETE FROM recent WHERE path = ?1",
            [path.to_string_lossy()],
        )?;
        Ok(())
    }

    pub fn recent(&self) -> Result<Vec<RecentProject>> {
        let mut query = self
            .0
            .prepare("SELECT path, opened_at FROM recent ORDER BY opened_at DESC")?;
        let rows = query.query_map([], |r| {
            Ok(RecentProject {
                path: PathBuf::from(r.get::<_, String>(0)?),
                opened_at_ms: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_is_ordered_unique_and_bounded() {
        let db = Database::in_memory().unwrap();
        for i in 0..20 {
            db.add_recent(Path::new(&format!("C:/work/{i}.rvproj")), i)
                .unwrap();
        }
        db.add_recent(Path::new("c:/WORK/15.rvproj"), 99).unwrap();
        let recent = db.recent().unwrap();
        assert_eq!(recent.len(), MAX_RECENT as usize);
        assert_eq!(recent[0].opened_at_ms, 99);
        db.remove_recent(&recent[0].path).unwrap();
        assert_eq!(db.recent().unwrap()[0].opened_at_ms, 19);
    }
}
