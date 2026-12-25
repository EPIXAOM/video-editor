use crate::{Command, EditError, Project};
use std::collections::VecDeque;
use std::sync::Arc;

/// ประวัติเก็บ Project ทั้งชุดต่อหนึ่งขั้น จึงไม่ต้องเขียนคำสั่งย้อนกลับของแต่ละคำสั่ง
#[derive(Debug)]
pub struct History {
    current: Arc<Project>,
    saved: Option<Arc<Project>>,
    undo: VecDeque<Arc<Project>>,
    redo: Vec<Arc<Project>>,
}

impl History {
    const LIMIT: usize = 200;

    /// Project ที่ยังไม่เคยบันทึก
    pub fn unsaved(project: Project) -> Self {
        Self {
            current: Arc::new(project),
            saved: None,
            undo: VecDeque::new(),
            redo: Vec::new(),
        }
    }

    /// Project ที่เพิ่งเปิดจากไฟล์
    pub fn opened(project: Project) -> Self {
        let mut history = Self::unsaved(project);
        history.mark_saved(&history.current());
        history
    }

    pub fn current(&self) -> Arc<Project> {
        Arc::clone(&self.current)
    }

    pub fn apply(&mut self, command: Command) -> Result<(), EditError> {
        let next = Arc::new(command.apply(&self.current)?);
        if self.undo.len() == Self::LIMIT {
            self.undo.pop_front();
        }
        self.undo
            .push_back(std::mem::replace(&mut self.current, next));
        self.redo.clear();
        Ok(())
    }

    /// แก้ขั้นล่าสุดแทนการเพิ่มขั้นใหม่ เช่นระหว่างลากค่า การลากหนึ่งครั้งจึงเลิกทำได้ในครั้งเดียว
    /// ถ้ายังไม่มีขั้นใดให้แก้ จะเพิ่มเป็นขั้นใหม่
    pub fn amend(&mut self, command: Command) -> Result<(), EditError> {
        if self.undo.is_empty() {
            return self.apply(command);
        }
        self.current = Arc::new(command.apply(&self.current)?);
        self.redo.clear();
        Ok(())
    }

    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop_back() else {
            return false;
        };
        self.redo
            .push(std::mem::replace(&mut self.current, previous));
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        self.undo
            .push_back(std::mem::replace(&mut self.current, next));
        true
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// รับชุดที่เขียนลงไฟล์จริง เพราะผู้ใช้อาจแก้ต่อระหว่างที่กำลังบันทึก
    pub fn mark_saved(&mut self, written: &Arc<Project>) {
        self.saved = Some(Arc::clone(written));
    }

    pub fn is_dirty(&self) -> bool {
        self.saved.as_ref() != Some(&self.current)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::*;
    use crate::{Settings, Ticks};
    use uuid::Uuid;

    fn media(path: &str) -> MediaRef {
        MediaRef {
            id: Uuid::new_v4(),
            path: path.into(),
            size_bytes: 1,
            fingerprint: String::new(),
            info: MediaInfo {
                kind: MediaKind::Audio,
                container: "wav".into(),
                duration: Some(Ticks(1)),
                video: None,
                audio: None,
                more_audio: None,
            },
        }
    }

    fn add(path: &str) -> Command {
        Command::AddMedia(vec![media(path)])
    }

    fn project() -> Project {
        let settings = Settings {
            width: 1920,
            height: 1080,
            frame_rate: FrameRate { num: 30, den: 1 },
            sample_rate: 48_000,
        };
        Project::new("p".into(), settings).unwrap()
    }

    #[test]
    fn undo_redo_and_dirty_state() {
        let mut h = History::opened(project());
        assert!(!h.is_dirty());
        let original = h.current();

        h.apply(add("a.mp4")).unwrap();
        let added = h.current();
        assert!(h.is_dirty());

        assert!(h.undo());
        assert_eq!(h.current(), original);
        assert!(!h.is_dirty(), "undo back to the saved state is clean");
        assert!(!h.undo());

        assert!(h.redo());
        assert_eq!(h.current(), added);
        h.undo();
        h.apply(add("c.mp4")).unwrap();
        assert!(!h.can_redo(), "a new edit discards redo");
    }

    #[test]
    fn edits_made_while_saving_stay_dirty() {
        let mut h = History::unsaved(project());
        let written = h.current();
        h.apply(add("a.mp4")).unwrap();
        h.mark_saved(&written);
        assert!(h.is_dirty());
    }

    #[test]
    fn duplicates_and_unknown_ids_change_nothing() {
        let mut h = History::opened(project());
        h.apply(add("C:/A.mp4")).unwrap();
        assert_eq!(h.apply(add("c:/a.MP4")), Err(EditError::NoChange));
        let id = Uuid::new_v4();
        let removed = h.apply(Command::RemoveMedia(vec![id]));
        assert_eq!(removed, Err(EditError::UnknownMedia(id)));
        assert_eq!(h.current().media.len(), 1);
    }

    #[test]
    fn history_is_bounded() {
        let mut h = History::opened(project());
        for i in 0..History::LIMIT + 5 {
            h.apply(add(&i.to_string())).unwrap();
        }
        let undone = std::iter::from_fn(|| h.undo().then_some(())).count();
        assert_eq!(undone, History::LIMIT);
    }
}
