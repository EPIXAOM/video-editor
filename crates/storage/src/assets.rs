//! ไฟล์ที่โปรแกรมสร้างให้โปรเจกต์ คือเสียงที่อัดและภาพนิ่ง และโปรเจกต์ที่ใช้ไฟล์เหล่านั้น

use crate::{StorageError, project_file};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use ts_rs::TS;
use ve_core::Project;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum AssetKind {
    Voice,
    Freeze,
}

impl AssetKind {
    pub const ALL: [Self; 2] = [Self::Voice, Self::Freeze];

    pub fn folder(self) -> &'static str {
        match self {
            Self::Voice => "voice",
            Self::Freeze => "freeze",
        }
    }

    /// ชื่อที่โปรแกรมตั้งให้ ไฟล์อื่นที่ผู้ใช้นำมาวางในโฟลเดอร์เดียวกันจึงไม่ถูกนับ
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Voice => "เสียงพากย์ ",
            Self::Freeze => "ภาพนิ่ง ",
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Voice => "wav",
            Self::Freeze => "png",
        }
    }

    /// None ถ้าโปรแกรมไม่ได้สร้างไฟล์นี้
    pub fn of(path: &Path) -> Option<Self> {
        let folder = path.parent()?.file_name()?;
        let name = path.file_name()?.to_string_lossy();
        Self::ALL.into_iter().find(|k| {
            folder == k.folder()
                && name.starts_with(k.prefix())
                && path.extension() == Some(OsStr::new(k.extension()))
        })
    }
}

/// `folder` ของโปรเจกต์ที่บันทึกแล้ว อยู่ข้างไฟล์โปรเจกต์
pub fn beside(project: &Path) -> PathBuf {
    let stem = project.file_stem().unwrap_or_default().to_string_lossy();
    project.with_file_name(format!("{stem}.assets"))
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, TS)]
#[ts(export, rename = "AssetUse")]
#[serde(rename_all = "camelCase")]
pub struct Use {
    pub project: String,
    /// เท็จคืออยู่ในรายการไฟล์ แต่ไม่มีบน Timeline
    pub on_timeline: bool,
}

#[derive(Debug)]
pub struct Asset {
    pub path: PathBuf,
    pub kind: AssetKind,
    pub size: u64,
    pub modified: SystemTime,
    /// ไฟล์โปรเจกต์ที่อยู่คู่กัน None คือสร้างก่อนบันทึกโปรเจกต์ครั้งแรก
    pub owner: Option<PathBuf>,
    pub used: Vec<Use>,
}

#[derive(Debug, Default)]
pub struct Assets {
    /// ใหม่สุดก่อน
    pub files: Vec<Asset>,
    /// โปรเจกต์ที่อ่านไม่ได้ จึงไม่รู้ว่าใช้ไฟล์ไหน
    pub unread: Vec<PathBuf>,
}

/// ใช้เทียบที่อยู่ Windows ไม่สนใจตัวพิมพ์เล็กใหญ่
pub fn key(path: &Path) -> String {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_owned());
    full.to_string_lossy().to_lowercase()
}

/// `known` คือโปรเจกต์ที่เคยเปิดหรือบันทึก `open` คืองานที่ยังอยู่ในโปรแกรมพร้อมชื่อ
pub fn find(data_dir: &Path, known: &[PathBuf], open: &[(String, &Project)]) -> Assets {
    let mut projects: BTreeMap<String, PathBuf> =
        known.iter().map(|p| (key(p), p.clone())).collect();
    // ไฟล์โปรเจกต์ที่เปลี่ยนชื่อหรือก๊อปปี้ไว้ข้างกันใช้ไฟล์ชุดเดียวกันได้ แม้ไม่เคยเปิด
    let homes: HashSet<PathBuf> = known
        .iter()
        .filter(|p| beside(p).is_dir())
        .filter_map(|p| p.parent().map(Path::to_owned))
        .collect();
    for path in homes.iter().flat_map(|d| list(d)) {
        if path.extension() == Some(OsStr::new(project_file::EXTENSION)) {
            projects.entry(key(&path)).or_insert(path);
        }
    }

    let mut uses: HashMap<String, BTreeMap<String, bool>> = HashMap::new();
    let mut unread = Vec::new();
    for (name, project) in open {
        note(&mut uses, name, project);
    }
    for path in projects.values() {
        match project_file::load(path) {
            Ok(project) => note(&mut uses, &project.name, &project),
            // ลบหรือย้ายไปแล้ว ถ้าโฟลเดอร์หายด้วยอาจเป็นไดรฟ์ที่ยังไม่ได้เสียบ
            Err(StorageError::NotFound(_)) if path.parent().is_some_and(Path::is_dir) => {}
            Err(e) => {
                tracing::warn!("cannot read {} for its files: {e}", path.display());
                unread.push(path.clone());
            }
        }
    }

    let places = std::iter::once((data_dir.to_owned(), None))
        .chain(projects.values().map(|p| (beside(p), Some(p.clone()))));
    let mut files: Vec<Asset> = places
        .flat_map(|(folder, owner)| {
            let all = AssetKind::ALL.map(|k| list(&folder.join(k.folder())));
            let owned = move |path| (path, owner.clone());
            all.into_iter().flatten().map(owned)
        })
        .filter_map(|(path, owner)| {
            let kind = AssetKind::of(&path)?;
            let info = path.metadata().ok().filter(|m| m.is_file())?;
            let used = uses.get(&key(&path)).into_iter().flatten();
            let used = used.map(|(project, &on_timeline)| Use {
                project: project.clone(),
                on_timeline,
            });
            Some(Asset {
                kind,
                size: info.len(),
                modified: info.modified().ok()?,
                owner,
                used: used.collect(),
                path,
            })
        })
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.modified));
    Assets { files, unread }
}

fn list(folder: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|e| e.path()).collect()
}

/// งานที่เปิดอยู่กับไฟล์ที่บันทึกไว้อาจต่างกัน ถ้าฉบับใดใช้อยู่ให้ถือว่าใช้
fn note(uses: &mut HashMap<String, BTreeMap<String, bool>>, name: &str, project: &Project) {
    let clips = project.tracks.iter().flat_map(|t| &t.clips);
    let placed: HashSet<_> = clips.map(|c| c.media_id).collect();
    for media in &project.media {
        if AssetKind::of(&media.path).is_some() {
            let by = uses.entry(key(&media.path)).or_default();
            *by.entry(name.to_owned()).or_default() |= placed.contains(&media.id);
        }
    }
}
