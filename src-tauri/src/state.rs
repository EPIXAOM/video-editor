use crate::error::UserError;
use crate::preferences::Preferences;
use crate::voice_commands::Voice;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::sync::Semaphore;
use ts_rs::TS;
use uuid::Uuid;
use ve_core::transition::TransitionView;
use ve_core::{History, Project};
use ve_library::Library;
use ve_media::cache::Cache;
use ve_media::encoders::EncoderStatus;
use ve_media::proxy::Proxies;
use ve_playback::Player;
use ve_storage::backup::BackupStore;
use ve_storage::database::Database;
use ve_storage::recovery::RecoveryStore;

const AUTOSAVE_INTERVAL: Duration = Duration::from_secs(5);
const THUMBNAIL_JOBS: usize = 3;
/// ถอดเสียงทั้งไฟล์ใช้ดิสก์มาก
const WAVEFORM_JOBS: usize = 2;
const EXIT_WAIT: Duration = Duration::from_secs(5);

/// Project ที่เปิดอยู่
pub struct Session {
    /// ชื่อไฟล์กู้คืนของการเปิดครั้งนี้
    pub id: Uuid,
    pub history: History,
    pub path: Option<PathBuf>,
    autosaved: Option<Arc<Project>>,
    /// การลากที่กำลังทำ และ Project หลังคำสั่งล่าสุดของการลากนั้น
    pub gesture: Option<(u32, Arc<Project>)>,
}

impl SessionView {
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl Session {
    pub fn new(id: Uuid, history: History, path: Option<PathBuf>) -> Self {
        Self {
            id,
            history,
            path,
            autosaved: None,
            gesture: None,
        }
    }

    pub fn view(&self) -> SessionView {
        let project = self.history.current();
        let name = self
            .path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map_or_else(|| project.name.clone(), |s| s.to_string_lossy().into());
        SessionView {
            name,
            path: self.path.clone(),
            dirty: self.history.is_dirty(),
            can_undo: self.history.can_undo(),
            can_redo: self.history.can_redo(),
            transitions: project.transition_views(),
            project,
        }
    }
}

#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    name: String,
    #[ts(type = "string | null")]
    path: Option<PathBuf>,
    dirty: bool,
    can_undo: bool,
    can_redo: bool,
    #[ts(as = "Project")]
    project: Arc<Project>,
    /// ช่วงที่ทำงานจริงของทุก Transition
    transitions: Vec<TransitionView>,
}

/// งานที่ทำได้ทีละหนึ่งและยกเลิกได้
#[derive(Default)]
pub struct JobSlot(Mutex<Option<Arc<AtomicBool>>>);

/// คืนสิทธิ์ให้งานถัดไปเสมอเมื่อ drop แม้เกิดข้อผิดพลาด
pub struct Running<'a> {
    slot: &'a JobSlot,
    cancel: Arc<AtomicBool>,
}

impl JobSlot {
    /// None เมื่องานก่อนหน้ายังไม่จบ
    pub fn start(&self) -> Option<Running<'_>> {
        let mut slot = lock(&self.0);
        if slot.is_some() {
            return None;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *slot = Some(Arc::clone(&cancel));
        Some(Running { slot: self, cancel })
    }

    pub fn cancel(&self) {
        if let Some(cancel) = lock(&self.0).as_ref() {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    /// ยกเลิกแล้วรอให้งานเก็บกวาดไฟล์ชั่วคราว
    fn cancel_and_wait(&self, limit: Duration) {
        self.cancel();
        let started = std::time::Instant::now();
        while lock(&self.0).is_some() && started.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Running<'_> {
    pub fn cancelled(&self) -> &AtomicBool {
        &self.cancel
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        *lock(&self.slot.0) = None;
    }
}

pub struct AppState {
    session: Mutex<Option<Session>>,
    /// กันไม่ให้ Auto Save เขียนไฟล์กู้คืนกลับมาหลังบันทึกหรือปิดไปแล้ว
    /// ถ้าต้องล็อกทั้งสองตัว ให้ล็อกตัวนี้ก่อน `session` เสมอ
    disk: Mutex<()>,
    pub database: Mutex<Database>,
    pub recovery: RecoveryStore,
    pub backups: BackupStore,
    pub import: JobSlot,
    pub export: JobSlot,
    pub last_export: Mutex<Option<PathBuf>>,
    /// None จนกว่าจะตรวจเครื่องเสร็จครั้งแรก
    pub encoders: Mutex<Option<Vec<EncoderStatus>>>,
    pub thumbnail_jobs: Semaphore,
    pub waveform_jobs: Semaphore,
    pub cache: Arc<Cache>,
    pub proxies: Proxies,
    pub preferences: Mutex<Preferences>,
    pub player: Player,
    pub library: Library,
    /// มีเมื่อหน้าต่างอัดเสียงเปิดอยู่เท่านั้น
    pub voice: Mutex<Option<Voice>>,
}

/// ข้อมูลในล็อกถูกแทนที่ทั้งชุดเสมอ จึงใช้ต่อได้แม้ thread อื่น panic
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AppState {
    pub fn new(
        database: Database,
        recovery: RecoveryStore,
        backups: BackupStore,
        cache: Arc<Cache>,
        proxies: Proxies,
        player: Player,
        library: Library,
    ) -> Self {
        Self {
            session: Mutex::new(None),
            disk: Mutex::new(()),
            recovery,
            backups,
            import: JobSlot::default(),
            export: JobSlot::default(),
            last_export: Mutex::new(None),
            encoders: Mutex::new(None),
            thumbnail_jobs: Semaphore::new(THUMBNAIL_JOBS),
            waveform_jobs: Semaphore::new(WAVEFORM_JOBS),
            cache,
            proxies,
            preferences: Mutex::new(Preferences::load(&database)),
            player,
            library,
            voice: Mutex::default(),
            database: Mutex::new(database),
        }
    }

    pub fn with_session<T>(
        &self,
        work: impl FnOnce(&mut Session) -> Result<T, UserError>,
    ) -> Result<T, UserError> {
        let mut guard = lock(&self.session);
        let session = guard.as_mut().ok_or_else(UserError::no_project)?;
        let before = session.history.current();
        let result = work(session);
        let after = session.history.current();
        drop(guard);
        if !Arc::ptr_eq(&before, &after) {
            self.player.set_project(Some(after));
            self.suggest_proxies();
        }
        result
    }

    pub fn project(&self) -> Option<Arc<Project>> {
        lock(&self.session).as_ref().map(|s| s.history.current())
    }

    pub fn view(&self) -> Option<SessionView> {
        lock(&self.session).as_ref().map(Session::view)
    }

    /// เปลี่ยน Project ที่เปิดอยู่ และลบไฟล์กู้คืนของตัวเดิม
    /// ผู้เรียกต้องถามผู้ใช้เรื่องงานที่ยังไม่บันทึกมาก่อนแล้ว
    pub fn replace(&self, next: Option<Session>) -> Result<(), UserError> {
        let _disk = lock(&self.disk);
        let next_id = next.as_ref().map(|s| s.id);
        let project = next.as_ref().map(|s| s.history.current());
        self.player.set_project(None);
        self.player.set_project(project);
        let old = std::mem::replace(&mut *lock(&self.session), next);
        self.suggest_proxies();
        match old {
            Some(old) if Some(old.id) != next_id => Ok(self.recovery.discard(old.id)?),
            _ => Ok(()),
        }
    }

    pub fn save(&self, path: PathBuf) -> Result<SessionView, UserError> {
        let _disk = lock(&self.disk);
        let project = self.with_session(|s| Ok(s.history.current()))?;
        // เก็บของเดิมไม่ได้ เช่นดิสก์ระบบเต็ม ต้องไม่ขวางการบันทึกงานล่าสุด
        if let Err(e) = self.backups.keep(&path) {
            tracing::warn!("cannot keep the previous version: {e}");
        }
        ve_storage::project_file::save(&path, &project)?;
        self.with_session(|s| {
            s.history.mark_saved(&project);
            s.path = Some(path);
            s.autosaved = None;
            if !s.history.is_dirty() {
                self.recovery.discard(s.id)?;
            }
            Ok(s.view())
        })
    }

    fn autosave(&self) {
        let _disk = lock(&self.disk);
        let (id, path, project) = {
            let session = lock(&self.session);
            let Some(s) = session.as_ref() else { return };
            let current = s.history.current();
            let unchanged = s
                .autosaved
                .as_ref()
                .is_some_and(|a| Arc::ptr_eq(a, &current));
            if unchanged || !s.history.is_dirty() {
                return;
            }
            (s.id, s.path.clone(), current)
        };
        match self.recovery.save(id, path.as_deref(), &project) {
            Ok(()) => {
                if let Some(s) = lock(&self.session).as_mut() {
                    s.autosaved = Some(project);
                }
            }
            Err(e) => tracing::error!("autosave failed: {e}"),
        }
    }

    pub fn autosave_forever(&self) -> ! {
        loop {
            std::thread::sleep(AUTOSAVE_INTERVAL);
            self.autosave();
        }
    }

    /// ปิดตามปกติ ถ้ายังมีงานไม่บันทึก (เช่น Windows สั่งปิด) ให้เก็บไฟล์กู้คืนไว้
    pub fn on_exit(&self) {
        self.export.cancel_and_wait(EXIT_WAIT);
        self.autosave();
        let clean = lock(&self.session)
            .as_ref()
            .filter(|s| !s.history.is_dirty())
            .map(|s| s.id);
        if let Some(id) = clean
            && let Err(e) = self.recovery.discard(id)
        {
            tracing::warn!("cannot remove recovery file: {e}");
        }
    }
}
