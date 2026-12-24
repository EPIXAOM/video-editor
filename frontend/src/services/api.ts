import { Channel, invoke } from "@tauri-apps/api/core";
import type { AudioCatalog } from "../generated/AudioCatalog";
import type { AudioFilter } from "../generated/AudioFilter";
import type { AudioPreset } from "../generated/AudioPreset";
import type { BinUse } from "../generated/BinUse";
import type { EffectCatalog } from "../generated/EffectCatalog";
import type { EffectPreset } from "../generated/EffectPreset";
import type { PlaceMode } from "../generated/PlaceMode";
import type { BinView } from "../generated/BinView";
import type { EncoderStatus } from "../generated/EncoderStatus";
import type { ExportFinished } from "../generated/ExportFinished";
import type { ExportProgress } from "../generated/ExportProgress";
import type { ExportSettings } from "../generated/ExportSettings";
import type { ImportProgress } from "../generated/ImportProgress";
import type { ImportReport } from "../generated/ImportReport";
import type { LibraryChange } from "../generated/LibraryChange";
import type { MediaRef } from "../generated/MediaRef";
import type { Preferences } from "../generated/Preferences";
import type { ProxyMessage } from "../generated/ProxyMessage";
import type { RelinkReport } from "../generated/RelinkReport";
import type { SessionView } from "../generated/SessionView";
import type { Settings } from "../generated/Settings";
import type { PlayerMessage } from "../generated/PlayerMessage";
import type { StartInfo } from "../generated/StartInfo";
import type { TimelineCommand } from "../generated/TimelineCommand";
import type { VersionItem } from "../generated/VersionItem";

type OnProgress = (progress: ImportProgress) => void;

function progressChannel<T>(onProgress: (progress: T) => void) {
  const channel = new Channel<T>();
  channel.onmessage = onProgress;
  return channel;
}

export type { EffectCatalog };

/** คำสั่งทั้งหมดที่หน้าจอเรียก Rust ได้ ค่า null แปลว่าผู้ใช้กดยกเลิกหน้าต่างเลือกไฟล์ */
export const api = {
  startInfo: () => invoke<StartInfo>("start_info"),
  sessionView: () => invoke<SessionView | null>("session_view"),
  newProject: (name: string, settings: Settings) =>
    invoke<SessionView>("new_project", { name, settings }),
  openProject: () => invoke<SessionView | null>("open_project"),
  openRecent: (path: string) => invoke<SessionView>("open_recent", { path }),
  saveProject: (choosePath: boolean) =>
    invoke<SessionView | null>("save_project", { choosePath }),
  closeProject: () => invoke<void>("close_project"),
  recoverProject: (id: string) => invoke<SessionView>("recover_project", { id }),
  discardRecovery: (id: string) => invoke<void>("discard_recovery", { id }),
  changeSettings: (settings: Settings) => invoke<SessionView>("change_settings", { settings }),
  projectVersions: () => invoke<VersionItem[]>("project_versions"),
  restoreVersion: (savedAt: number) => invoke<SessionView>("restore_version", { savedAt }),
  undo: () => invoke<SessionView>("undo"),
  effectCatalog: () => invoke<EffectCatalog>("effect_catalog"),
  effectPresets: () => invoke<EffectPreset[]>("effect_presets"),
  savePreset: (clip: string, name: string, colorOnly: boolean) => invoke<EffectPreset>("save_preset", { clip, name, colorOnly }),
  renamePreset: (id: string, name: string) => invoke<void>("rename_preset", { id, name }),
  duplicatePreset: (id: string) => invoke<EffectPreset>("duplicate_preset", { id }),
  deletePreset: (id: string) => invoke<void>("delete_preset", { id }),
  exportPreset: (id: string) => invoke<string | null>("export_preset", { id }),
  importPreset: () => invoke<EffectPreset | null>("import_preset"),
  audioCatalog: () => invoke<AudioCatalog>("audio_catalog"),
  audioPresets: () => invoke<AudioPreset[]>("audio_presets"),
  /** track เป็น null คือ Master */
  saveAudioPreset: (track: string | null, name: string) => invoke<AudioPreset>("save_audio_preset", { track, name }),
  renameAudioPreset: (id: string, name: string) => invoke<void>("rename_audio_preset", { id, name }),
  deleteAudioPreset: (id: string) => invoke<void>("delete_audio_preset", { id }),
  /** dB ที่แต่ละความถี่ */
  filterResponse: (filter: AudioFilter, sampleRate: number, frequencies: number[]) =>
    invoke<number[]>("filter_response", { filter, sampleRate, frequencies }),
  redo: () => invoke<SessionView>("redo"),
  importDialog: (onProgress: OnProgress) =>
    invoke<ImportReport | null>("import_dialog", { progress: progressChannel(onProgress) }),
  importFolderDialog: (onProgress: OnProgress) =>
    invoke<ImportReport | null>("import_folder_dialog", { progress: progressChannel(onProgress) }),
  importPaths: (paths: string[], onProgress: OnProgress) =>
    invoke<ImportReport>("import_paths", { paths, progress: progressChannel(onProgress) }),
  cancelImport: () => invoke<void>("cancel_import"),
  removeMedia: (ids: string[]) => invoke<SessionView>("remove_media", { ids }),
  relinkMedia: (id: string) => invoke<RelinkReport | null>("relink_media", { id }),
  missingMedia: () => invoke<string[]>("missing_media"),
  libraryAttach: (onChange: (change: LibraryChange) => void) =>
    invoke<void>("library_attach", { channel: progressChannel(onChange) }),
  libraryBins: () => invoke<BinView[]>("library_bins"),
  binFiles: (id: string) => invoke<MediaRef[]>("bin_files", { id }),
  addBin: () => invoke<string | null>("add_bin"),
  removeBin: (id: string) => invoke<void>("remove_bin", { id }),
  rescanBin: (id: string) => invoke<void>("rescan_bin", { id }),
  /** at เป็น null คือวางต่อท้าย ใช้เมื่อ place เป็นจริง */
  useBinFiles: (ids: string[], place: boolean, at: number | null, track: string | null = null, mode: PlaceMode | null = null) =>
    invoke<BinUse>("use_bin_files", { ids, place, at, track, mode }),
  waveform: (id: string) => invoke<ArrayBuffer>("media_waveform", { id }),
  preferences: () => invoke<Preferences>("preferences"),
  setPreferences: (preferences: Preferences) => invoke<Preferences>("set_preferences", { preferences }),
  /** ขนาดเป็น byte */
  cacheSize: () => invoke<number>("cache_size"),
  clearCache: () => invoke<number>("clear_cache"),
  proxyAttach: (onMessage: (message: ProxyMessage) => void) =>
    invoke<void>("proxy_attach", { channel: progressChannel(onMessage) }),
  /** คืนจำนวนไฟล์ที่เข้าคิว */
  makeProxies: (ids: string[]) => invoke<number>("make_proxies", { ids }),
  cancelProxies: () => invoke<void>("cancel_proxies"),
  thumbnail: (id: string) => invoke<ArrayBuffer>("media_thumbnail", { id }),
  /** คำสั่งที่มี gesture เดียวกันติดกันรวมเป็นขั้นเดียวของ Undo เช่นระหว่างลากค่า */
  editTimeline: (command: TimelineCommand, gesture: number | null = null) =>
    invoke<SessionView>("edit_timeline", { command, gesture }),
  /** สัดส่วนของจอจากซ้ายที่แสดงภาพก่อนปรับสี 0 คือปิด */
  setCompare: (split: number) => invoke<void>("set_compare", { split }),
  /** insert จริงคือแทรกลง Timeline ไม่ใช่เพิ่มเข้า Media อย่างเดียว */
  freezeFrame: (frame: number, insert: boolean) => invoke<SessionView>("freeze_frame", { frame, insert }),
  /** null คือผู้ใช้ยกเลิก */
  exportFrame: (frame: number) => invoke<string | null>("export_frame", { frame }),
  /** ภาพมาเป็น ArrayBuffer สถานะและข้อผิดพลาดมาเป็น PlayerMessage */
  playerAttach: (onMessage: (message: ArrayBuffer | PlayerMessage) => void) => {
    const channel = new Channel<ArrayBuffer | PlayerMessage>();
    channel.onmessage = onMessage;
    return invoke<void>("player_attach", { channel });
  },
  playerPlay: (from: number, token: number, audioDelayMs: number, speed: number) =>
    invoke<void>("player_play", { from, token, audioDelayMs, speed }),
  playerPause: () => invoke<void>("player_pause"),
  playerSeek: (frame: number, token: number) => invoke<void>("player_seek", { frame, token }),
  checkEncoders: () => invoke<EncoderStatus[]>("check_encoders"),
  pickExportPath: () => invoke<string | null>("pick_export_path"),
  exportEstimate: (settings: ExportSettings) => invoke<number>("export_estimate", { settings }),
  /** null คือผู้ใช้ยกเลิก */
  exportVideo: (settings: ExportSettings, onProgress: (progress: ExportProgress) => void) =>
    invoke<ExportFinished | null>("export_video", { settings, progress: progressChannel(onProgress) }),
  cancelExport: () => invoke<void>("cancel_export"),
  showExport: (play: boolean) => invoke<void>("show_export", { play }),
  revealMedia: (id: string) => invoke<void>("reveal_media", { id }),
};
