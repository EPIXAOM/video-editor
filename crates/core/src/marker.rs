//! Marker บน Timeline: จุดเดียว หรือช่วงที่ลากกำหนดไว้ อยู่ที่เวลาของ Timeline ไม่ผูกกับคลิป

use crate::timeline::Frame;
use crate::{EditError, Project};
use serde::{Deserialize, Serialize};
use ts_rs::TS;
use uuid::Uuid;

pub type MarkerId = Uuid;

pub const MAX_MARKERS: usize = 2000;
pub const MAX_NAME: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum MarkerColor {
    #[default]
    Blue,
    Green,
    Yellow,
    Orange,
    Red,
    Purple,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Marker {
    #[ts(type = "string")]
    pub id: MarkerId,
    #[ts(type = "number")]
    pub start: Frame,
    /// 0 คือจุดเดียว มากกว่านั้นคือช่วง
    #[ts(type = "number")]
    pub length: Frame,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub color: MarkerColor,
}

impl Marker {
    fn check(&self) -> bool {
        self.start >= 0 && self.length >= 0 && self.name.chars().count() <= MAX_NAME
    }
}

/// ค่าที่ไม่ระบุคงเดิม
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct MarkerPatch {
    #[ts(optional, type = "number")]
    pub start: Option<Frame>,
    #[ts(optional, type = "number")]
    pub length: Option<Frame>,
    #[ts(optional, as = "Option<String>")]
    pub name: Option<String>,
    #[ts(optional, as = "Option<MarkerColor>")]
    pub color: Option<MarkerColor>,
}

impl MarkerPatch {
    fn put(self, marker: &mut Marker) {
        if let Some(start) = self.start {
            marker.start = start.max(0);
        }
        if let Some(length) = self.length {
            marker.length = length.max(0);
        }
        if let Some(name) = self.name {
            marker.name = name.trim().chars().take(MAX_NAME).collect();
        }
        if let Some(color) = self.color {
            marker.color = color;
        }
    }
}

/// กฎของ Marker ทั้งชุด: ค่าอยู่ในช่วง ไม่ซ้ำ และเรียงตามเวลา
pub fn markers_ok(markers: &[Marker]) -> bool {
    let mut ids = std::collections::HashSet::new();
    markers.len() <= MAX_MARKERS
        && markers.iter().all(|m| m.check() && ids.insert(m.id))
        && markers.is_sorted_by_key(|m| m.start)
}

fn sort(markers: &mut [Marker]) {
    markers.sort_by_key(|m| m.start);
}

pub(crate) fn add(project: &mut Project, patch: MarkerPatch) -> Result<(), EditError> {
    if project.markers.len() >= MAX_MARKERS {
        return Err(EditError::TooManyMarkers);
    }
    let mut marker = Marker {
        id: Uuid::new_v4(),
        start: 0,
        length: 0,
        name: String::new(),
        color: MarkerColor::default(),
    };
    patch.put(&mut marker);
    project.markers.push(marker);
    sort(&mut project.markers);
    Ok(())
}

pub(crate) fn set(
    project: &mut Project,
    id: MarkerId,
    patch: MarkerPatch,
) -> Result<(), EditError> {
    let marker = project.markers.iter_mut().find(|m| m.id == id);
    patch.put(marker.ok_or(EditError::UnknownMarker(id))?);
    sort(&mut project.markers);
    Ok(())
}

pub(crate) fn remove(project: &mut Project, ids: &[MarkerId]) -> Result<(), EditError> {
    let known = |id: &&MarkerId| project.markers.iter().any(|m| m.id == **id);
    if let Some(id) = ids.iter().find(|id| !known(id)) {
        return Err(EditError::UnknownMarker(*id));
    }
    project.markers.retain(|m| !ids.contains(&m.id));
    Ok(())
}
