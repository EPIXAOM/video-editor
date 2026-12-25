import {
  ArrowLeftToLine, ArrowRightFromLine, FastForward, Rewind, ArrowRightToLine, AudioLines, BetweenVerticalStart, ClipboardPaste, ClipboardPlus,
  ClipboardX, Copy, CopyPlus, Eraser, Film, PencilLine, SquareDashedMousePointer, ChevronFirst, ChevronLast, Clapperboard, FilePlus2, FoldHorizontal, FolderInput, FolderMinus, FolderSync, Folders, FolderOpen, FolderPlus, FolderSearch,
  Bookmark, Captions, Mic, History, House, ImageDown, LayoutPanelLeft, Zap, ImagePlus, Import, Snowflake,
  type LucideIcon, Magnet, Maximize, MoveHorizontal, Palette, Pause, Play, Rabbit, Redo2, RefreshCw, Replace, Save, SaveAll, Scissors, Settings, Settings2, SlidersVertical,
  StepBack, StepForward, Link2, Unlink2, Trash2, Type, Undo2, WandSparkles, ZoomIn, ZoomOut,
} from "lucide-react";
import { actions, setWorkspace, useApp } from "./stores/app";
import { exporter, useExport } from "./stores/export";
import { library } from "./stores/library";
import { player, timelineEnd, usePlayer } from "./stores/player";
import { markers } from "./stores/markers";
import { preferences } from "./stores/preferences";
import { subtitles } from "./stores/subtitles";
import { texts } from "./stores/text";
import { voice } from "./stores/voice";
import { timelineView, useTimeline } from "./stores/timeline";
import { canLink } from "./timeline/sounds";
import { allClips, clipEnd, clipUnder, copyItems, itemsSpan, linkedIds } from "./timeline/geometry";

type State = ReturnType<typeof useApp.getState>;

/** ปุ่ม เมนูคลิกขวา และคีย์ลัดเรียกคำสั่งจากที่นี่ที่เดียว */
export interface AppCommand {
  label: string;
  icon: LucideIcon;
  /** ใช้ `KeyboardEvent.code` เพื่อให้ทำงานแม้คีย์บอร์ดเป็นภาษาไทย */
  key?: { code: string; ctrl?: boolean; shift?: boolean; text: string };
  /** กดค้างแล้วทำซ้ำได้ */
  repeat?: boolean;
  enabled: (state: State) => boolean;
  run: () => void;
}

const inProject = (s: State) => s.view !== null;
const idle = (s: State) => s.importing === null;
const single = (s: State) => s.selection.size === 1;
const menuTrack = (s: State) => s.view?.project.tracks.find((t) => t.id === useTimeline.getState().menuTrack);
const chosenClips = (s: State) => s.clips.size > 0;
const canPaste = (s: State) => s.view !== null && useTimeline.getState().clipboard.length > 0;
const hasMarkers = (s: State) => (s.view?.project.markers?.length ?? 0) > 0;
const hasClips = (s: State) => s.view?.project.tracks.some((t) => t.clips.length > 0) ?? false;

function split() {
  const at = usePlayer.getState().frame;
  const { view, clips } = useApp.getState();
  const all = view?.project.tracks.flatMap((t) => t.clips) ?? [];
  const cut = all.filter((c) => c.start < at && at < clipEnd(c));
  // ถ้าคลิปที่เลือกไม่ได้อยู่ใต้ Playhead ผู้ใช้น่าจะหมายถึงคลิปที่เห็นบนจอ
  const chosen = cut.filter((c) => clips.has(c.id)).map((c) => c.id);
  if (cut.length > 0) void actions.editTimeline({ type: "split", at, clips: chosen });
  else useApp.setState({ notice: "เลื่อน Playhead ไปกลางคลิปก่อนจึงตัดได้" });
}

function copy() {
  const { view, clips } = useApp.getState();
  if (!view) return;
  const clipboard = copyItems(view.project, clips);
  useTimeline.setState({ clipboard });
  useApp.setState({ notice: `คัดลอก ${clipboard.length} คลิป` });
}

/** วางที่ Playhead แล้วเลื่อน Playhead ไปท้ายส่วนที่วาง เหมือนพิมพ์ต่อ */
async function paste(insert: boolean, at = usePlayer.getState().frame) {
  const items = useTimeline.getState().clipboard;
  const before = useApp.getState().view;
  await actions.editTimeline({ type: "paste", items, at, insert });
  if (useApp.getState().view !== before) player.seek(at + itemsSpan(items));
}

/** เลือกต่อเฉพาะ `keep` ถ้ายังเลือกทั้งชุด การลากครั้งถัดไปจะย้ายไปด้วยกันเหมือนยังไม่แยก */
export async function unlink(clips: string[], keep: string[]) {
  const before = useApp.getState().view;
  await actions.editTimeline({ type: "unlink", clips });
  if (useApp.getState().view !== before) useApp.setState({ clips: new Set(keep.length > 0 ? keep : clips.slice(0, 1)) });
}

async function link() {
  const { view, clips } = useApp.getState();
  await actions.editTimeline({ type: "link", clips: [...clips] });
  const after = useApp.getState().view;
  if (after && after !== view) useApp.setState({ clips: new Set([...clips].flatMap((id) => linkedIds(after.project, id))) });
}

function duplicate() {
  const { view, clips } = useApp.getState();
  if (!view) return;
  const items = copyItems(view.project, clips);
  // คลิปที่ลิงก์กันมีช่วงเวลาเดียวกัน ท้ายของคลิปที่เลือกจึงเป็นท้ายของชุด
  const chosen = view.project.tracks.flatMap((t) => t.clips).filter((c) => clips.has(c.id));
  const end = Math.max(...chosen.map(clipEnd));
  void actions.editTimeline({ type: "paste", items, at: end, insert: true });
}

function rippleTrim(edge: "start" | "end") {
  const at = usePlayer.getState().frame;
  const { view, clips } = useApp.getState();
  const clip = view && clipUnder(view.project, at, clips);
  if (!clip || at === clip.start) {
    useApp.setState({ notice: "เลื่อน Playhead ไปกลางคลิปก่อนจึงตัดได้" });
    return;
  }
  void (async () => {
    const before = useApp.getState().view;
    await actions.editTimeline({ type: "rippleTrim", clip: clip.id, edge, to: at });
    // ส่วนที่อยู่หลัง Playhead เลื่อนมาที่ต้นคลิป
    if (edge === "start" && useApp.getState().view !== before) player.seek(clip.start);
  })();
}

export const commands = {
  home: { label: "หน้าแรก", icon: House, enabled: inProject, run: () => void actions.goHome() },
  open: {
    label: "เปิดโปรเจกต์", icon: FolderOpen, key: { code: "KeyO", ctrl: true, text: "Ctrl+O" },
    enabled: () => true, run: () => void actions.openProject(),
  },
  save: {
    label: "บันทึก", icon: Save, key: { code: "KeyS", ctrl: true, text: "Ctrl+S" },
    enabled: inProject, run: () => void actions.save(),
  },
  saveAs: {
    label: "บันทึกเป็นไฟล์อื่น", icon: SaveAll,
    key: { code: "KeyS", ctrl: true, shift: true, text: "Ctrl+Shift+S" },
    enabled: inProject, run: () => void actions.saveAs(),
  },
  undo: {
    label: "เลิกทำ", icon: Undo2, key: { code: "KeyZ", ctrl: true, text: "Ctrl+Z" }, repeat: true,
    enabled: (s) => s.view?.canUndo ?? false, run: () => void actions.undo(),
  },
  redo: {
    label: "ทำซ้ำ", icon: Redo2, key: { code: "KeyY", ctrl: true, text: "Ctrl+Y" }, repeat: true,
    enabled: (s) => s.view?.canRedo ?? false, run: () => void actions.redo(),
  },
  export: {
    label: "ส่งออก", icon: Clapperboard, key: { code: "KeyE", ctrl: true, text: "Ctrl+E" },
    enabled: (s) => hasClips(s) && idle(s), run: () => exporter.open(),
  },
  import: {
    label: "นำเข้าไฟล์", icon: Import, key: { code: "KeyI", ctrl: true, text: "Ctrl+I" },
    enabled: (s) => inProject(s) && idle(s), run: () => void actions.importDialog(),
  },
  importFolder: {
    label: "นำเข้าทั้งโฟลเดอร์", icon: FolderInput,
    key: { code: "KeyI", ctrl: true, shift: true, text: "Ctrl+Shift+I" },
    enabled: (s) => inProject(s) && idle(s), run: () => void actions.importFolder(),
  },
  newFolder: {
    label: "สร้างโฟลเดอร์ใหม่", icon: FolderPlus,
    enabled: (s) => inProject(s) && s.source === null, run: () => void actions.newFolder(),
  },
  renameFolder: {
    label: "เปลี่ยนชื่อโฟลเดอร์", icon: PencilLine, key: { code: "F2", text: "F2" },
    enabled: (s) => s.source === null && s.folders.size === 1,
    run: () => useApp.setState({ namingFolder: [...useApp.getState().folders][0] ?? null }),
  },
  dissolveFolder: {
    label: "ยุบโฟลเดอร์ (เก็บของข้างในไว้)", icon: Folders,
    enabled: (s) => s.source === null && s.folders.size === 1,
    run: () => {
      const [folder] = useApp.getState().folders;
      if (folder) void actions.editTimeline({ type: "dissolveFolder", folder });
    },
  },
  relink: {
    label: "ค้นหาไฟล์ที่ย้ายไป", icon: Replace,
    enabled: (s) => single(s) && s.missing.has([...s.selection][0] ?? ""),
    run: () => {
      const [id] = useApp.getState().selection;
      if (id) void actions.relink(id);
    },
  },
  addBin: {
    label: "เพิ่ม Smart Bin (โฟลเดอร์ที่ให้โปรแกรมเฝ้าดู)", icon: FolderSync,
    enabled: () => true, run: () => void library.add(),
  },
  rescanBin: {
    label: "อ่านโฟลเดอร์ใหม่", icon: RefreshCw,
    enabled: (s) => s.source !== null, run: () => void library.rescan(),
  },
  removeBin: {
    label: "นำโฟลเดอร์ออกจาก Smart Bin", icon: FolderMinus,
    enabled: (s) => s.source !== null, run: () => void library.remove(),
  },
  addToProject: {
    label: "เพิ่มเข้าโปรเจกต์", icon: FilePlus2,
    enabled: (s) => s.source !== null && s.selection.size + s.folders.size > 0, run: () => void actions.addToProject(),
  },
  makeProxy: {
    label: "สร้าง Proxy ให้เล่นลื่นขึ้น", icon: Rabbit,
    enabled: (s) => s.source === null && s.selection.size > 0, run: () => void preferences.makeProxies(),
  },
  preferences: {
    label: "ตั้งค่าโปรแกรม", icon: Settings, key: { code: "Comma", ctrl: true, text: "Ctrl+," },
    enabled: () => true, run: () => useApp.setState({ dialog: "preferences" }),
  },
  settings: {
    label: "แก้ค่าโปรเจกต์", icon: Settings2,
    enabled: inProject, run: () => useApp.setState({ dialog: "settings" }),
  },
  versions: {
    label: "เวอร์ชันก่อนหน้า", icon: History,
    enabled: (s) => Boolean(s.view?.path), run: () => useApp.setState({ dialog: "versions" }),
  },
  append: {
    label: "วางต่อท้าย Timeline", icon: ArrowRightToLine, key: { code: "KeyE", text: "E" },
    enabled: (s) => s.selection.size > 0, run: () => void actions.placeSelected(null),
  },
  remove: {
    label: "นำออกจากโปรเจกต์", icon: Trash2, key: { code: "Delete", text: "Delete" },
    enabled: (s) => s.source === null && s.selection.size + s.folders.size > 0, run: () => void actions.removeSelected(),
  },
  reveal: {
    label: "แสดงใน File Explorer", icon: FolderSearch,
    enabled: single,
    run: () => {
      const [id] = useApp.getState().selection;
      if (id) void actions.reveal(id);
    },
  },

  play: {
    label: "เล่น", icon: Play, key: { code: "Space", text: "Space" },
    enabled: hasClips, run: () => player.toggle(),
  },
  pause: { label: "หยุด (Space)", icon: Pause, enabled: hasClips, run: () => player.pause() },
  stepBack: {
    label: "ถอยหนึ่งเฟรม", icon: StepBack, key: { code: "ArrowLeft", text: "←" }, repeat: true,
    enabled: hasClips, run: () => player.step(-1),
  },
  stepForward: {
    label: "ไปหนึ่งเฟรม", icon: StepForward, key: { code: "ArrowRight", text: "→" }, repeat: true,
    enabled: hasClips, run: () => player.step(1),
  },
  toStart: {
    label: "ไปต้น Timeline", icon: ChevronFirst, key: { code: "Home", text: "Home" },
    enabled: hasClips, run: () => player.seek(0),
  },
  toEnd: {
    label: "ไปท้าย Timeline", icon: ChevronLast, key: { code: "End", text: "End" },
    enabled: hasClips, run: () => player.step(timelineEnd()),
  },
  fullscreen: {
    label: "เต็มจอ", icon: Maximize, key: { code: "KeyF", text: "F" },
    enabled: hasClips, run: () => void actions.setFullscreen(!useApp.getState().fullscreen),
  },

  split: {
    label: "ตัดที่ Playhead", icon: Scissors, key: { code: "KeyS", text: "S" },
    enabled: hasClips, run: split,
  },
  removeClips: {
    label: "ลบคลิป", icon: Trash2, key: { code: "Delete", text: "Delete" },
    enabled: (s) => s.clips.size > 0,
    run: () => void actions.editTimeline({ type: "delete", clips: [...useApp.getState().clips] }),
  },
  rippleDelete: {
    label: "ลบคลิปและปิดช่องว่าง", icon: Eraser, key: { code: "Delete", shift: true, text: "Shift+Delete" },
    enabled: chosenClips,
    run: () => void actions.editTimeline({ type: "rippleDelete", clips: [...useApp.getState().clips] }),
  },
  unlinkSound: {
    label: "แยกเสียงออกจากคลิป", icon: Unlink2, key: { code: "KeyL", ctrl: true, shift: true, text: "Ctrl+Shift+L" },
    enabled: (s) => s.view !== null && allClips(s.view.project).some((c) => s.clips.has(c.id) && c.link !== null),
    run: () => {
      const { view, clips } = useApp.getState();
      if (view) void unlink([...clips], allClips(view.project, "visual").filter((c) => clips.has(c.id)).map((c) => c.id));
    },
  },
  linkSound: {
    label: "รวมเสียงกลับเข้าคลิป", icon: Link2, key: { code: "KeyL", ctrl: true, text: "Ctrl+L" },
    enabled: (s) => s.view !== null && canLink(s.view.project, s.clips),
    run: () => void link(),
  },
  selectAllClips: {
    label: "เลือกทุกคลิป", icon: SquareDashedMousePointer, key: { code: "KeyA", ctrl: true, text: "Ctrl+A" },
    enabled: hasClips,
    run: () => {
      const all = useApp.getState().view?.project.tracks.flatMap((t) => t.clips) ?? [];
      useApp.setState({ clips: new Set(all.map((c) => c.id)), selection: new Set(), anchor: null });
    },
  },
  copyClips: {
    label: "คัดลอกคลิป", icon: Copy, key: { code: "KeyC", ctrl: true, text: "Ctrl+C" },
    enabled: chosenClips, run: copy,
  },
  cutClips: {
    label: "ตัดคลิปไปวางที่อื่น", icon: ClipboardX, key: { code: "KeyX", ctrl: true, text: "Ctrl+X" },
    enabled: chosenClips,
    run: () => {
      copy();
      void actions.editTimeline({ type: "delete", clips: [...useApp.getState().clips] });
    },
  },
  pasteClips: {
    label: "วางทับที่ Playhead", icon: ClipboardPaste, key: { code: "KeyV", ctrl: true, text: "Ctrl+V" },
    enabled: canPaste, run: () => void paste(false),
  },
  pasteInsert: {
    label: "วางแทรกที่ Playhead", icon: ClipboardPlus, key: { code: "KeyV", ctrl: true, shift: true, text: "Ctrl+Shift+V" },
    enabled: canPaste, run: () => void paste(true),
  },
  duplicateClips: {
    label: "ทำซ้ำคลิป", icon: CopyPlus, key: { code: "KeyD", ctrl: true, text: "Ctrl+D" },
    enabled: chosenClips, run: duplicate,
  },
  insertMedia: {
    label: "แทรกที่ Playhead", icon: BetweenVerticalStart, key: { code: "Comma", text: "," },
    enabled: (s) => s.selection.size > 0 && s.view !== null,
    run: () => void actions.placeSelected(usePlayer.getState().frame, null, "insert"),
  },
  overwriteMedia: {
    label: "วางทับที่ Playhead", icon: Replace, key: { code: "Period", text: "." },
    enabled: (s) => s.selection.size > 0 && s.view !== null,
    run: () => void actions.placeSelected(usePlayer.getState().frame, null, "overwrite"),
  },
  editWorkspace: {
    label: "หน้าตัดต่อ", icon: LayoutPanelLeft, key: { code: "Digit1", ctrl: true, text: "Ctrl+1" },
    enabled: inProject, run: () => setWorkspace("edit"),
  },
  cutWorkspace: {
    label: "หน้า Cut", icon: Zap, key: { code: "Digit2", ctrl: true, text: "Ctrl+2" },
    enabled: inProject,
    run: () => {
      setWorkspace("cut");
      // หน้า Cut เห็นทั้ง Timeline เสมอ จะได้รู้ว่ากำลังวางตรงไหนของเรื่อง
      requestAnimationFrame(() => timelineView.fit());
    },
  },
  effectsWorkspace: {
    label: "หน้า Effects", icon: WandSparkles, key: { code: "Digit3", ctrl: true, text: "Ctrl+3" },
    enabled: inProject, run: () => setWorkspace("effects"),
  },
  colorWorkspace: {
    label: "หน้า Color", icon: Palette, key: { code: "Digit4", ctrl: true, text: "Ctrl+4" },
    enabled: inProject, run: () => setWorkspace("color"),
  },
  audioWorkspace: {
    label: "หน้า Audio", icon: SlidersVertical, key: { code: "Digit5", ctrl: true, text: "Ctrl+5" },
    enabled: inProject, run: () => setWorkspace("audio"),
  },
  playFaster: {
    label: "เล่นเร็วขึ้น", icon: FastForward, key: { code: "KeyL", text: "L" },
    enabled: hasClips, run: () => player.shuttle(1),
  },
  playSlower: {
    label: "เล่นช้าลง", icon: Rewind, key: { code: "KeyJ", text: "J" },
    enabled: hasClips, run: () => player.shuttle(-1),
  },
  freezeInsert: {
    label: "แทรกภาพนิ่งที่ Playhead", icon: Snowflake, key: { code: "KeyF", shift: true, text: "Shift+F" },
    enabled: hasClips, run: () => void actions.freezeFrame(usePlayer.getState().frame, true),
  },
  freezeToMedia: {
    label: "สร้างภาพนิ่งไว้ในไฟล์ของโปรเจกต์", icon: ImagePlus, key: { code: "KeyF", ctrl: true, shift: true, text: "Ctrl+Shift+F" },
    enabled: hasClips, run: () => void actions.freezeFrame(usePlayer.getState().frame, false),
  },
  exportFrame: {
    label: "บันทึกเฟรมเป็นภาพ", icon: ImageDown, key: { code: "KeyE", ctrl: true, shift: true, text: "Ctrl+Shift+E" },
    enabled: hasClips, run: () => void actions.exportFrame(usePlayer.getState().frame),
  },
  rippleTrimStart: {
    label: "ตัดหัวคลิปถึง Playhead และปิดช่องว่าง", icon: ArrowLeftToLine, key: { code: "KeyQ", text: "Q" },
    enabled: hasClips, run: () => rippleTrim("start"),
  },
  rippleTrimEnd: {
    label: "ตัดท้ายคลิปจาก Playhead และปิดช่องว่าง", icon: ArrowRightFromLine, key: { code: "KeyW", text: "W" },
    enabled: hasClips, run: () => rippleTrim("end"),
  },
  addText: {
    label: "เพิ่มข้อความที่ Playhead", icon: Type, key: { code: "KeyT", text: "T" },
    enabled: inProject, run: () => void texts.addPlain(),
  },
  recordVoice: {
    label: "อัดเสียงพากย์", icon: Mic, key: { code: "KeyR", text: "R" },
    enabled: inProject, run: voice.open,
  },
  addSubtitle: {
    label: "เพิ่มคำบรรยายที่ Playhead", icon: Captions, key: { code: "KeyT", shift: true, text: "Shift+T" },
    enabled: inProject, run: () => void subtitles.addAtPlayhead(),
  },
  importSubtitles: {
    label: "นำเข้าคำบรรยาย SRT หรือ WebVTT", icon: Import,
    enabled: inProject, run: () => void subtitles.import(),
  },
  addMarker: {
    label: "ปัก Marker ที่ Playhead", icon: Bookmark, key: { code: "KeyM", text: "M" },
    enabled: inProject, run: markers.addAtPlayhead,
  },
  previousMarker: {
    label: "ไป Marker ก่อนหน้า", icon: ChevronFirst, key: { code: "ArrowLeft", shift: true, text: "Shift+←" }, repeat: true,
    enabled: hasMarkers, run: () => markers.jump(-1),
  },
  nextMarker: {
    label: "ไป Marker ถัดไป", icon: ChevronLast, key: { code: "ArrowRight", shift: true, text: "Shift+→" }, repeat: true,
    enabled: hasMarkers, run: () => markers.jump(1),
  },
  addVisualTrack: {
    label: "เพิ่ม track ภาพ", icon: Film,
    enabled: inProject, run: () => void actions.editTimeline({ type: "addTrack", kind: "visual" }),
  },
  addAudioTrack: {
    label: "เพิ่ม track เสียง", icon: AudioLines,
    enabled: inProject, run: () => void actions.editTimeline({ type: "addTrack", kind: "audio" }),
  },
  renameTrack: {
    label: "เปลี่ยนชื่อ track", icon: PencilLine,
    enabled: (s) => menuTrack(s) !== undefined,
    run: () => useTimeline.setState({ editingTrack: useTimeline.getState().menuTrack }),
  },
  removeTrack: {
    label: "ลบ track", icon: Trash2,
    enabled: (s) => {
      const track = menuTrack(s);
      const same = s.view?.project.tracks.filter((t) => t.kind === track?.kind) ?? [];
      return !!track && !track.locked && same.length > 1;
    },
    run: () => {
      const track = useTimeline.getState().menuTrack;
      if (track) void actions.editTimeline({ type: "removeTrack", track });
    },
  },
  closeGaps: {
    label: "เรียงคลิปให้ชิดกัน", icon: FoldHorizontal,
    enabled: hasClips, run: () => void actions.editTimeline({ type: "closeGaps" }),
  },
  snapping: {
    label: "ดูดติดขอบคลิป", icon: Magnet, key: { code: "KeyN", text: "N" },
    enabled: inProject, run: timelineView.toggleSnapping,
  },
  zoomIn: {
    label: "ขยาย Timeline", icon: ZoomIn, key: { code: "Equal", text: "=" }, repeat: true,
    enabled: hasClips, run: () => timelineView.zoomBy(1.5),
  },
  zoomOut: {
    label: "ย่อ Timeline", icon: ZoomOut, key: { code: "Minus", text: "-" }, repeat: true,
    enabled: hasClips, run: () => timelineView.zoomBy(1 / 1.5),
  },
  fitTimeline: {
    label: "ให้เห็นทั้ง Timeline", icon: MoveHorizontal, key: { code: "KeyZ", shift: true, text: "Shift+Z" },
    enabled: hasClips, run: timelineView.fit,
  },
} satisfies Record<string, AppCommand>;

export type CommandId = keyof typeof commands;

export function tooltip(command: AppCommand): string {
  return command.key ? `${command.label} (${command.key.text})` : command.label;
}

const SLIDER_KEYS = new Set(["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Home", "End", "PageUp", "PageDown"]);

export function handleShortcut(event: KeyboardEvent) {
  if (event.defaultPrevented) return;
  const typing = event.target instanceof Element && event.target.closest("input:not([type=range]), select, textarea");
  // แถบเลื่อนใช้เองเฉพาะปุ่มที่ปรับค่า คีย์ลัดอื่นเช่น Ctrl+Z และเล่น ใช้ได้ทันทีหลังลาก
  const slider = event.target instanceof Element && event.target.closest("input[type=range]");
  if (slider && !event.ctrlKey && SLIDER_KEYS.has(event.code)) return;
  const state = useApp.getState();
  if (document.querySelector("dialog[open]")) return;
  if (state.afterUnsaved || state.report || state.dialog || useExport.getState().step.name !== "closed") return;
  if (event.code === "Escape" && state.fullscreen) {
    void actions.setFullscreen(false);
    return;
  }
  for (const command of Object.values(commands) as AppCommand[]) {
    const { key } = command;
    if (!key || key.code !== event.code || event.altKey) continue;
    if ((key.ctrl ?? false) !== event.ctrlKey || (key.shift ?? false) !== event.shiftKey) continue;
    // ในช่องข้อความ ให้ Ctrl+Z และ Delete แก้ข้อความตามปกติ
    if (typing && command !== commands.save && command !== commands.saveAs) return;
    // ปุ่มเดียวกันใช้กับหลายคำสั่งได้ เช่น Delete กับไฟล์หรือคลิป
    if (!command.enabled(state)) continue;
    event.preventDefault();
    if (!event.repeat || command.repeat) command.run();
    return;
  }
  // กันไม่ให้ WebView ทำคำสั่งของตัวเอง เช่น พิมพ์หรือโหลดหน้าใหม่
  if (event.ctrlKey && ["KeyS", "KeyO", "KeyP", "KeyF", "KeyR"].includes(event.code)) event.preventDefault();
}
