//! โฟลเดอร์ของไฟล์ในโปรเจกต์ ใช้จัดระเบียบเท่านั้น ไม่ย้ายไฟล์จริงบนดิสก์

use crate::Project;
use crate::command::{EditError, remove_media};
use crate::media::MediaId;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use ts_rs::TS;
use uuid::Uuid;

pub type FolderId = Uuid;

pub const MAX_FOLDERS: usize = 20_000;
/// เท่ากับชื่อโฟลเดอร์ที่ยาวที่สุดของ Windows
pub const MAX_NAME: usize = 255;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    #[ts(type = "string")]
    pub id: FolderId,
    pub name: String,
    /// None คืออยู่ชั้นนอกสุด
    #[ts(type = "string | null")]
    pub parent: Option<FolderId>,
    /// ไฟล์ที่อยู่ในโฟลเดอร์นี้โดยตรง ไฟล์ที่ไม่อยู่ในโฟลเดอร์ใดอยู่ชั้นนอกสุด
    #[ts(type = "string[]")]
    pub media: Vec<MediaId>,
    /// แสดงเป็นปุ่มบนแถบไฟล์
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub pinned: bool,
}

/// กฎของโฟลเดอร์ทั้งชุด: แม่มีจริงและไม่วนเป็นวง ไฟล์มีจริงและอยู่ได้ที่เดียว
pub fn folders_ok(project: &Project) -> bool {
    let folders = &project.folders;
    if folders.is_empty() {
        return true;
    }
    let parents: HashMap<_, _> = folders.iter().map(|f| (f.id, f.parent)).collect();
    if folders.len() > MAX_FOLDERS || parents.len() != folders.len() {
        return false;
    }
    let mut rooted = HashSet::new();
    for folder in folders {
        let mut path = HashSet::new();
        let mut at = Some(folder.id);
        while let Some(id) = at.filter(|id| !rooted.contains(id)) {
            let Some(parent) = parents.get(&id) else {
                return false;
            };
            if !path.insert(id) {
                return false;
            }
            at = *parent;
        }
        rooted.extend(path);
    }
    let known: HashSet<_> = project.media.iter().map(|m| m.id).collect();
    let mut filed = HashSet::new();
    folders
        .iter()
        .all(|f| clean(&f.name).is_some_and(|n| n == f.name))
        && folders
            .iter()
            .flat_map(|f| &f.media)
            .all(|id| known.contains(id) && filed.insert(*id))
}

fn clean(name: &str) -> Option<String> {
    let name: String = name.trim().chars().take(MAX_NAME).collect();
    let name = name.trim_end().to_owned();
    (!name.is_empty()).then_some(name)
}

fn check(project: &Project, id: FolderId) -> Result<(), EditError> {
    let found = project.folders.iter().any(|f| f.id == id);
    found.then_some(()).ok_or(EditError::UnknownFolder(id))
}

fn find(project: &mut Project, id: FolderId) -> Result<&mut Folder, EditError> {
    let mut folders = project.folders.iter_mut();
    folders
        .find(|f| f.id == id)
        .ok_or(EditError::UnknownFolder(id))
}

fn create(
    project: &mut Project,
    parent: Option<FolderId>,
    name: String,
) -> Result<FolderId, EditError> {
    if project.folders.len() >= MAX_FOLDERS {
        return Err(EditError::TooManyFolders);
    }
    let id = Uuid::new_v4();
    project.folders.push(Folder {
        id,
        name,
        parent,
        media: Vec::new(),
        pinned: false,
    });
    Ok(id)
}

/// ชื่อที่ซ้ำกับโฟลเดอร์ข้างกันได้เลขต่อท้าย
pub(crate) fn add(
    project: &mut Project,
    parent: Option<FolderId>,
    name: &str,
) -> Result<(), EditError> {
    if let Some(parent) = parent {
        check(project, parent)?;
    }
    let name = clean(name).ok_or(EditError::BadFolderName)?;
    let beside = project.folders.iter().filter(|f| f.parent == parent);
    let taken: HashSet<String> = beside.map(|f| f.name.to_lowercase()).collect();
    let numbered = (2..).map(|n| format!("{name} ({n})"));
    let mut names = std::iter::once(name.clone()).chain(numbered);
    let free = names.find(|n| !taken.contains(&n.to_lowercase()));
    create(project, parent, free.unwrap_or(name)).map(|_| ())
}

pub(crate) fn rename(project: &mut Project, id: FolderId, name: &str) -> Result<(), EditError> {
    let name = clean(name).ok_or(EditError::BadFolderName)?;
    find(project, id)?.name = name;
    Ok(())
}

pub(crate) fn pin(project: &mut Project, id: FolderId, pinned: bool) -> Result<(), EditError> {
    find(project, id)?.pinned = pinned;
    Ok(())
}

/// โฟลเดอร์เหล่านี้และทุกโฟลเดอร์ข้างใน
fn with_inner(project: &Project, ids: &[FolderId]) -> HashSet<FolderId> {
    let mut inside: HashMap<FolderId, Vec<FolderId>> = HashMap::new();
    for folder in &project.folders {
        if let Some(parent) = folder.parent {
            inside.entry(parent).or_default().push(folder.id);
        }
    }
    let mut all = HashSet::new();
    let mut waiting = ids.to_vec();
    while let Some(id) = waiting.pop() {
        if all.insert(id) {
            waiting.extend(inside.get(&id).into_iter().flatten());
        }
    }
    all
}

/// `to` ไม่มีค่าคือย้ายออกไปชั้นนอกสุด
pub(crate) fn move_to(
    project: &mut Project,
    media: &[MediaId],
    folders: &[FolderId],
    to: Option<FolderId>,
) -> Result<(), EditError> {
    if let Some(to) = to {
        check(project, to)?;
        if with_inner(project, folders).contains(&to) {
            return Err(EditError::FolderInItself);
        }
    }
    for &id in folders {
        find(project, id)?.parent = to;
    }
    // ไฟล์ที่อยู่ที่นั่นแล้วคงที่เดิม
    let there: HashSet<MediaId> = match to {
        Some(to) => find(project, to)?.media.iter().copied().collect(),
        None => HashSet::new(),
    };
    let known: HashSet<MediaId> = project.media.iter().map(|m| m.id).collect();
    if let Some(&id) = media.iter().find(|id| !known.contains(id)) {
        return Err(EditError::UnknownMedia(id));
    }
    let mut seen = HashSet::new();
    let moving: Vec<MediaId> = media
        .iter()
        .copied()
        .filter(|id| !there.contains(id) && seen.insert(*id))
        .collect();
    for folder in &mut project.folders {
        folder.media.retain(|id| !seen.contains(id));
    }
    if let Some(to) = to {
        find(project, to)?.media.extend(moving);
    }
    Ok(())
}

/// นำโฟลเดอร์ออกแต่เก็บของข้างในไว้ที่ชั้นเดิมของโฟลเดอร์
pub(crate) fn dissolve(project: &mut Project, id: FolderId) -> Result<(), EditError> {
    let folder = find(project, id)?.clone();
    project.folders.retain(|f| f.id != id);
    for inner in &mut project.folders {
        if inner.parent == Some(id) {
            inner.parent = folder.parent;
        }
    }
    if let Some(parent) = folder.parent {
        find(project, parent)?.media.extend(folder.media);
    }
    Ok(())
}

/// นำโฟลเดอร์และทุกอย่างข้างในออกจากโปรเจกต์ พร้อมไฟล์อื่นที่เลือกไว้ด้วยกัน
pub(crate) fn remove(
    project: &mut Project,
    media: Vec<MediaId>,
    folders: &[FolderId],
) -> Result<(), EditError> {
    for &id in folders {
        check(project, id)?;
    }
    let gone = with_inner(project, folders);
    let inside = project.folders.iter().filter(|f| gone.contains(&f.id));
    let mut all = media;
    all.extend(inside.flat_map(|f| &f.media));
    remove_media(project, &all)?;
    project.folders.retain(|f| !gone.contains(&f.id));
    Ok(())
}

/// จัดไฟล์ที่นำเข้าลงโฟลเดอร์ตามชื่อแต่ละชั้น เริ่มจาก `into`
/// โฟลเดอร์ที่ชื่อเดียวกันมีอยู่แล้วถูกใช้ต่อ ไฟล์ที่ผู้ใช้จัดไว้แล้วไม่ถูกย้าย
pub(crate) fn file(
    project: &mut Project,
    into: Option<FolderId>,
    items: Vec<(Vec<String>, MediaId)>,
) -> Result<(), EditError> {
    // อาจถูกลบไประหว่างอ่านไฟล์
    let into = into.filter(|id| check(project, *id).is_ok());
    let known: HashSet<MediaId> = project.media.iter().map(|m| m.id).collect();
    let mut filed: HashSet<MediaId> = project
        .folders
        .iter()
        .flat_map(|f| f.media.iter().copied())
        .collect();
    let mut by_name: HashMap<(Option<FolderId>, String), FolderId> = HashMap::new();
    for folder in &project.folders {
        let key = (folder.parent, folder.name.to_lowercase());
        by_name.entry(key).or_insert(folder.id);
    }
    let mut additions: HashMap<FolderId, Vec<MediaId>> = HashMap::new();
    for (names, media) in items {
        if !known.contains(&media) || filed.contains(&media) {
            continue;
        }
        let mut at = into;
        for name in names.iter().filter_map(|n| clean(n)) {
            let key = (at, name.to_lowercase());
            let id = match by_name.get(&key) {
                Some(&id) => id,
                None => create(project, at, name)?,
            };
            by_name.insert(key, id);
            at = Some(id);
        }
        if let Some(folder) = at {
            filed.insert(media);
            additions.entry(folder).or_default().push(media);
        }
    }
    for folder in &mut project.folders {
        folder
            .media
            .extend(additions.remove(&folder.id).unwrap_or_default());
    }
    Ok(())
}
