import { getCurrentWindow } from "@tauri-apps/api/window";
import { create } from "zustand";
import type { BinView } from "../generated/BinView";
import type { Folder } from "../generated/Folder";
import type { ImportProgress } from "../generated/ImportProgress";
import type { PlaceMode } from "../generated/PlaceMode";
import type { ImportReport } from "../generated/ImportReport";
import type { MediaRef } from "../generated/MediaRef";
import type { RelinkReport } from "../generated/RelinkReport";
import type { SessionView } from "../generated/SessionView";
import type { Settings } from "../generated/Settings";
import type { StartInfo } from "../generated/StartInfo";
import type { TimelineCommand } from "../generated/TimelineCommand";
import type { UserError } from "../generated/UserError";
import { chosenFiles, treeOf } from "../editor/folders";
import { type Filter, NO_FILTER, type SortKey } from "../editor/mediaList";
import { api } from "../services/api";
import { toUserError } from "../services/errors";
import { library } from "./library";
import { attachPlayer } from "./player";
import { preferences } from "./preferences";
import { clearThumbnails } from "../services/thumbnails";
import { missingSoundsNotice } from "../timeline/sounds";
import { clearWaveforms } from "../services/waveforms";

/** สำเนาของ Project สำหรับแสดงผล ตัวจริงอยู่ใน Rust และแก้ได้ผ่าน `api` เท่านั้น */
interface AppStore {
  ready: boolean;
  view: SessionView | null;
  start: StartInfo | null;
  bins: BinView[];
  /** Smart Bin ที่กำลังดู null คือไฟล์ในโปรเจกต์ */
  source: string | null;
  binFiles: MediaRef[];
  /** โฟลเดอร์จริงข้างใน Smart Bin ที่กำลังดู */
  binFolders: Folder[];
  /** แยกจากของโปรเจกต์ กลับไปดูโปรเจกต์แล้วจึงอยู่ที่เดิม */
  openBinFolder: string | null;
  missing: ReadonlySet<string>;
  /** ฟอนต์ที่ข้อความในโปรเจกต์ใช้แต่ไม่มีในเครื่อง */
  missingFonts: ReadonlySet<string>;
  /** ไฟล์ที่เลือก เลือกไฟล์กับคลิปพร้อมกันไม่ได้ เพื่อให้ปุ่ม Delete ชัดเจน */
  selection: ReadonlySet<string>;
  /** โฟลเดอร์ที่เลือกในแถบไฟล์ เลือกพร้อมไฟล์ได้ */
  folders: ReadonlySet<string>;
  /** โฟลเดอร์ของโปรเจกต์ที่เปิดดูอยู่ null คือชั้นนอกสุด */
  openFolder: string | null;
  /** โฟลเดอร์ที่กำลังพิมพ์ชื่อ */
  namingFolder: string | null;
  /** คลิปที่เลือกบน Timeline รวมคลิปที่ลิงก์กัน */
  clips: ReadonlySet<string>;
  anchor: string | null;
  search: string;
  filter: Filter;
  sort: SortKey;
  layout: "grid" | "list";
  importing: ImportProgress | null;
  report: ImportReport | null;
  notice: string | null;
  error: UserError | null;
  fullscreen: boolean;
  dialog: "settings" | "versions" | "preferences" | null;
  /** หมวดของหน้าตั้งค่าที่เปิดล่าสุด */
  preferencesTab: PreferencesTab;
  /** การจัดวางแผง เป็นค่าของเครื่อง ไม่ใช่ของโปรเจกต์ */
  workspace: Workspace;
  /** แท็บทางซ้ายของหน้าตัดต่อ */
  library: "media" | "titles" | "subtitles" | "effects";
  /** แท็บของแผงรายละเอียดที่เลือกไว้ คลิปข้อความจำแยกจากคลิปอื่น */
  clipTab: ClipTab;
  textTab: ClipTab;
  /** สิ่งที่จะทำต่อเมื่อผู้ใช้ตอบเรื่องงานที่ยังไม่บันทึก */
  afterUnsaved: (() => Promise<void>) | null;
}

export type PreferencesTab = "general" | "voice" | "shortcuts" | "storage";
export type ClipTab = "text" | "visual" | "effects" | "sound";
export type Workspace = "edit" | "cut" | "effects" | "color" | "audio";
const WORKSPACE_KEY = "ve.workspace";

function savedWorkspace(): Workspace {
  const saved = localStorage.getItem(WORKSPACE_KEY);
  return saved === "cut" || saved === "effects" || saved === "color" || saved === "audio" ? saved : "edit";
}

export const useApp = create<AppStore>(() => ({
  ready: false,
  view: null,
  start: null,
  bins: [],
  source: null,
  binFiles: [],
  binFolders: [],
  openBinFolder: null,
  missing: new Set(),
  missingFonts: new Set(),
  selection: new Set(),
  folders: new Set(),
  openFolder: null,
  namingFolder: null,
  clips: new Set(),
  anchor: null,
  search: "",
  filter: NO_FILTER,
  sort: "added",
  layout: "grid",
  importing: null,
  report: null,
  notice: null,
  error: null,
  fullscreen: false,
  dialog: null,
  preferencesTab: "general",
  workspace: savedWorkspace(),
  library: "media",
  clipTab: "visual",
  textTab: "text",
  afterUnsaved: null,
}));

export function setWorkspace(workspace: Workspace) {
  localStorage.setItem(WORKSPACE_KEY, workspace);
  useApp.setState({ workspace });
}

const { setState: set, getState: get } = useApp;

// การเลือกอย่างอื่นต้องเลิกเลือกโฟลเดอร์ ไม่อย่างนั้น Delete จะลบโฟลเดอร์ที่ผู้ใช้ไม่ได้มองอยู่
useApp.subscribe((now, before) => {
  if (now.selection !== before.selection && now.folders === before.folders && now.folders.size > 0) set({ folders: new Set() });
});

// ใครกำลังเลือก Effect อยู่ ต้องเห็นค่าของ Effect ทันทีหลังใส่
const choosingEffects = (s: AppStore) => s.workspace === "effects" || (s.workspace === "edit" && s.library === "effects");
useApp.subscribe((now, before) => {
  if (choosingEffects(now) && !choosingEffects(before)) set({ clipTab: "effects", textTab: "effects" });
});
if (choosingEffects(get())) set({ clipTab: "effects", textTab: "effects" });

const NONE: MediaRef[] = [];
/** ไฟล์ที่รายการกำลังแสดง ก่อนค้นหาและกรอง */
export const browserMedia = (s: AppStore): MediaRef[] =>
  s.source === null ? (s.view?.project.media ?? NONE) : s.binFiles;

export async function attempt(work: () => Promise<void>): Promise<void> {
  set({ error: null, notice: null });
  try {
    await work();
  } catch (e) {
    set({ error: toUserError(e) });
  }
}

async function refreshMissing() {
  if (!get().view) return;
  set({ missing: new Set(await api.missingMedia()) });
  await refreshFonts(true);
}

const usedFonts = () =>
  [...new Set(get().view?.project.tracks.flatMap((t) => t.clips.flatMap((c) => c.text?.font ?? [])))].sort().join("\n");
let checkedFonts = "";

/** `again` คือตรวจแม้โปรเจกต์ใช้ฟอนต์ชุดเดิม เพราะผู้ใช้อาจเพิ่งติดตั้งฟอนต์ */
async function refreshFonts(again: boolean) {
  const fonts = usedFonts();
  if (!again && fonts === checkedFonts) return;
  checkedFonts = fonts;
  const missingFonts = new Set(fonts ? await api.missingFonts() : []);
  if (missingFonts.size > 0 || get().missingFonts.size > 0) set({ missingFonts });
}

/** ใช้เมื่อเปลี่ยน Project */
async function enter(view: SessionView | null) {
  if (!view) return;
  clearThumbnails();
  clearWaveforms();
  set({
    view, selection: new Set(), clips: new Set(), anchor: null, search: "", missing: new Set(), missingFonts: new Set(), dialog: null,
    source: null, binFiles: [], binFolders: [], openBinFolder: null, filter: NO_FILTER, folders: new Set(), openFolder: null, namingFolder: null,
  });
  await refreshMissing();
  const fonts = [...get().missingFonts];
  if (fonts.length > 0) set({ notice: `ไม่พบฟอนต์ ${fonts.join(", ")} ในเครื่องนี้ ข้อความที่ใช้จะแสดงด้วย Leelawadee UI แทน` });
}

/** ใช้หลังแก้ไขใน Project เดิม ตัดรายการที่หายไปออกจากการเลือก */
function update(view: SessionView) {
  const ids = new Set(view.project.media.map((m) => m.id));
  const clips = new Set(view.project.tracks.flatMap((t) => t.clips.map((c) => c.id)));
  const keep = (chosen: ReadonlySet<string>, all: Set<string>) =>
    new Set([...chosen].filter((id) => all.has(id)));
  const { source, selection, view: before } = get();
  const known = new Set(view.project.folders?.map((f) => f.id));
  // โฟลเดอร์ที่เปิดอยู่ถูกลบหรือเลิกทำไปแล้ว กลับไปชั้นที่ยังมีอยู่
  let { openFolder } = get();
  while (openFolder && !known.has(openFolder)) {
    openFolder = before?.project.folders?.find((f) => f.id === openFolder)?.parent ?? null;
  }
  set({
    view, openFolder, folders: source ? get().folders : keep(get().folders, known), selection: source ? selection : keep(selection, ids), clips: keep(get().clips, clips),
  });
  refreshFonts(false).catch(() => {});
}

/** ตำแหน่งไฟล์สื่ออาจเปลี่ยนไปด้วย */
function replaced(view: SessionView) {
  update(view);
  refreshMissing().catch(() => {});
}

/** ถามเรื่องงานที่ยังไม่บันทึกก่อนทำสิ่งที่จะปิด Project */
async function guard(action: () => Promise<void>) {
  if (get().view?.dirty) set({ afterUnsaved: () => attempt(action) });
  else await attempt(action);
}

async function save(choosePath: boolean): Promise<boolean> {
  let saved = false;
  await attempt(async () => {
    const view = await api.saveProject(choosePath);
    if (view) {
      set({ view, notice: "บันทึกแล้ว" });
      saved = true;
    }
  });
  return saved;
}

/** ไฟล์ที่นำเข้าลงในโฟลเดอร์ที่ผู้ใช้เห็นอยู่ */
const target = () => (get().source === null ? get().openFolder : null);

async function runImport(
  start: (onProgress: (p: ImportProgress) => void) => Promise<ImportReport | null>,
) {
  await attempt(async () => {
    try {
      const report = await start((importing) => set({ importing }));
      if (!report) return;
      library.show(null);
      update(report.view);
      if (report.failures.length > 0) set({ report });
      else set({ notice: importNotice(report) });
      await refreshMissing();
    } finally {
      set({ importing: null });
    }
  });
}

export function relinkNotice(report: RelinkReport): string {
  const found = report.alsoFound > 0
    ? `พบไฟล์แล้ว และจับคู่ไฟล์อื่นให้อีก ${report.alsoFound} ไฟล์`
    : report.different ? "เปลี่ยนไปใช้ไฟล์ที่เลือกแล้ว เนื้อหาไม่ตรงกับไฟล์เดิม โปรดตรวจจุดตัด" : "พบไฟล์แล้ว";
  return report.stillMissing > 0 ? `${found} · ยังไม่พบ ${report.stillMissing} ไฟล์` : found;
}

export function importNotice(report: ImportReport): string {
  if (report.cancelled) return "ยกเลิกแล้ว ไม่มีไฟล์ถูกเพิ่ม";
  const parts = [`เพิ่ม ${report.added} ไฟล์`];
  if (report.alreadyPresent > 0) parts.push(`ข้าม ${report.alreadyPresent} ไฟล์ที่มีอยู่แล้ว`);
  return parts.join(" · ");
}

async function loadStart() {
  set({ start: await api.startInfo() });
}

export const actions = {
  init: () =>
    attempt(async () => {
      await attachPlayer();
      await library.attach();
      await preferences.load();
      const view = await api.sessionView();
      await enter(view);
      await loadStart();
    }).finally(() => set({ ready: true })),

  newProject: (name: string, settings: Settings) =>
    attempt(async () => enter(await api.newProject(name, settings))),
  openProject: () => guard(async () => enter(await api.openProject())),
  openRecent: (path: string) =>
    attempt(async () => {
      try {
        await enter(await api.openRecent(path));
      } finally {
        await loadStart();
      }
    }),
  recover: (id: string) => attempt(async () => enter(await api.recoverProject(id))),
  discardRecovery: (id: string) =>
    attempt(async () => {
      await api.discardRecovery(id);
      await loadStart();
    }),
  save: () => save(false),
  saveAs: () => save(true),
  goHome: () =>
    guard(async () => {
      await api.closeProject();
      clearThumbnails();
      set({ view: null });
      await loadStart();
    }),
  quit: () =>
    guard(async () => {
      await api.closeProject();
      await getCurrentWindow().destroy();
    }),

  answerUnsaved: async (answer: "save" | "discard" | "cancel") => {
    const next = get().afterUnsaved;
    set({ afterUnsaved: null });
    if (answer === "cancel" || !next) return;
    if (answer === "save" && !(await save(false))) return;
    await next();
  },

  /** ผลของคำสั่งที่แก้โปรเจกต์นอก `editTimeline` */
  accept: update,

  editTimeline: (command: TimelineCommand, gesture: number | null = null) =>
    attempt(async () => update(await api.editTimeline(command, gesture))),
  freezeFrame: (frame: number, insert: boolean) =>
    attempt(async () => {
      update(await api.freezeFrame(frame, insert));
      set({ notice: insert ? "แทรกภาพนิ่งแล้ว ลากขอบคลิปหรือตั้งความยาวเริ่มต้นได้ในตั้งค่าโปรแกรม" : "เพิ่มภาพนิ่งในไฟล์ของโปรเจกต์แล้ว" });
    }),
  exportFrame: (frame: number) =>
    attempt(async () => {
      const path = await api.exportFrame(frame);
      if (path) set({ notice: `บันทึกภาพแล้วที่ ${path}` });
    }),
  /** วางไฟล์ที่เลือกบน Timeline ตามลำดับในโปรเจกต์ null คือต่อท้าย track null คือ track แรกที่ไม่ล็อก */
  placeSelected: async (at: number | null, track: string | null = null, mode: PlaceMode | null = null): Promise<void> => {
    const { source, selection } = get();
    const media = browserMedia(get()).filter((m) => selection.has(m.id)).map((m) => m.id);
    if (media.length === 0) return;
    const before = get().view;
    if (source) await attempt(async () => update((await api.placeBinFiles(media, at, track, mode)).view));
    else await actions.editTimeline({ type: "place", media, at, ...(track ? { track } : {}), ...(mode ? { mode } : {}) });
    const after = get().view;
    const notice = before && after && before !== after ? missingSoundsNotice(before.project, after.project) : null;
    if (notice) set({ notice });
  },
  addToProject: () =>
    attempt(async () => {
      const { binFiles, binFolders, selection, folders } = get();
      const chosen = chosenFiles(treeOf(binFolders), binFiles, selection, folders);
      const { view, added } = await api.addBinFiles(chosen.ids, chosen.folders);
      update(view);
      set({ notice: added > 0 ? `เพิ่ม ${added} ไฟล์เข้าโปรเจกต์` : "ไฟล์ที่เลือกมีในโปรเจกต์อยู่แล้ว" });
    }),
  setFullscreen: (fullscreen: boolean) =>
    attempt(async () => {
      await getCurrentWindow().setFullscreen(fullscreen);
      set({ fullscreen });
    }),
  undo: () => attempt(async () => replaced(await api.undo())),
  redo: () => attempt(async () => replaced(await api.redo())),
  changeSettings: (settings: Settings) =>
    attempt(async () => update(await api.changeSettings(settings))),
  restoreVersion: (savedAt: number) =>
    attempt(async () => {
      replaced(await api.restoreVersion(savedAt));
      set({ notice: "เปลี่ยนเป็นเวอร์ชันที่เลือกแล้ว ไฟล์ยังไม่ถูกเขียนทับจนกว่าจะบันทึก เลิกทำได้ด้วย Ctrl+Z" });
    }),
  fail: (e: unknown) => set({ error: toUserError(e) }),

  importDialog: () => runImport((p) => api.importDialog(target(), p)),
  importFolder: () => runImport((p) => api.importFolderDialog(target(), p)),
  importPaths: (paths: string[]) => runImport((p) => api.importPaths(paths, target(), p)),
  cancelImport: () => attempt(api.cancelImport),
  /** ให้ผู้ใช้ชี้ตำแหน่งใหม่ของไฟล์ ไฟล์อื่นที่ย้ายไปด้วยกันจะถูกจับคู่ให้ */
  relink: (id: string) =>
    attempt(async () => {
      const report = await api.relinkMedia(id);
      if (!report) return;
      update(report.view);
      set({ notice: relinkNotice(report) });
      await refreshMissing();
    }),
  /** ย้ายไฟล์ที่โปรแกรมสร้างไป Recycle Bin ผู้เรียกแสดงข้อผิดพลาดเอง */
  recycleAssets: async (paths: string[]) => {
    const report = await api.recycleAssets(paths);
    if (report.view) {
      update(report.view);
      await refreshMissing();
    }
    return report;
  },
  removeSelected: () =>
    attempt(async () => {
      const [media, folders] = [[...get().selection], [...get().folders]];
      if (media.length + folders.length > 0) update(await api.removeMedia(media, folders));
    }),
  goToFolder: (folder: string | null) =>
    set({ ...(get().source ? { openBinFolder: folder } : { openFolder: folder }), selection: new Set(), folders: new Set(), clips: new Set(), anchor: null, namingFolder: null, search: "", filter: NO_FILTER }),
  /** สร้างในโฟลเดอร์ที่เปิดอยู่ แล้วพิมพ์ชื่อต่อได้ทันที */
  newFolder: async () => {
    const old = new Set(get().view?.project.folders?.map((f) => f.id));
    set({ search: "", filter: NO_FILTER });
    await actions.editTimeline({ type: "addFolder", parent: get().openFolder, name: "โฟลเดอร์ใหม่" });
    const added = get().view?.project.folders?.find((f) => !old.has(f.id));
    if (added) set({ namingFolder: added.id, folders: new Set([added.id]), selection: new Set(), clips: new Set(), anchor: added.id });
  },
  renameFolder: async (folder: string, name: string) => {
    set({ namingFolder: null });
    const old = get().view?.project.folders?.find((f) => f.id === folder);
    if (old && name.trim() && name.trim() !== old.name) await actions.editTimeline({ type: "renameFolder", folder, name });
  },
  /** ย้ายสิ่งที่เลือกไว้ */
  moveSelected: async (to: string | null) => {
    const project = get().view?.project;
    const home = new Map(project?.folders?.flatMap((f) => f.media.map((m) => [m, f.id] as const)));
    const parent = new Map(project?.folders?.map((f) => [f.id, f.parent]));
    const media = [...get().selection].filter((id) => (home.get(id) ?? null) !== to);
    const folders = [...get().folders].filter((id) => id !== to && parent.get(id) !== to);
    if (media.length + folders.length === 0) return;
    await actions.editTimeline({ type: "moveToFolder", media, folders, to });
  },
  reveal: (id: string) => attempt(() => api.revealMedia(id)),
  /** ทำเบื้องหลังเมื่อกลับมาที่หน้าต่าง จึงต้องไม่ลบข้อความที่ผู้ใช้กำลังอ่าน */
  refreshMissing: () => refreshMissing().catch(() => {}),
};
