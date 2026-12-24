import { create } from "zustand";
import type { AudioCatalog } from "../generated/AudioCatalog";
import type { AudioFilter } from "../generated/AudioFilter";
import type { AudioPreset } from "../generated/AudioPreset";
import type { Track } from "../generated/Track";
import { api } from "../services/api";
import { actions, attempt, useApp } from "../stores/app";
import { presets } from "../stores/presets";

interface AudioStore {
  /** รายการ Filter จาก Rust อ่านครั้งเดียว */
  catalog: AudioCatalog | null;
  presets: AudioPreset[] | null;
  /** ช่องที่เลือกใน Mixer: id ของ track หรือ null คือ Master undefined คือยังไม่ได้เลือก */
  bus: string | null | undefined;
  /** ใช้ Preset แล้วเอา Filter เดิมออก */
  replace: boolean;
}

export const useAudio = create<AudioStore>(() => ({ catalog: null, presets: null, bus: undefined, replace: true }));
const { setState: set, getState: get } = useAudio;

/** ช่องหนึ่งใน Mixer `id` ว่างคือ Master */
export interface Bus {
  id: string | null;
  name: string;
  gainDb: number;
  filters: AudioFilter[];
  locked: boolean;
  track: Track | null;
}

/** ช่องที่กำลังปรับ ถ้า track ที่เลือกถูกลบไปแล้วใช้ track เสียงแรก */
export function useBus(): Bus | null {
  const project = useApp((s) => s.view?.project);
  const chosen = useAudio((s) => s.bus);
  if (!project) return null;
  const { master } = project;
  if (chosen === null) return { id: null, name: "Master", ...master, locked: false, track: null };
  const tracks = project.tracks.filter((t) => t.kind === "audio");
  const track = tracks.find((t) => t.id === chosen) ?? tracks[0];
  return track ? { id: track.id, name: track.name, gainDb: track.gainDb, filters: track.filters, locked: track.locked, track } : null;
}

async function change(work: () => Promise<string | null>) {
  await attempt(async () => {
    const notice = await work();
    set({ presets: await api.audioPresets() });
    if (notice) useApp.setState({ notice });
  });
}

export const audio = {
  load: () =>
    attempt(async () => {
      if (!get().catalog) set({ catalog: await api.audioCatalog() });
      set({ presets: await api.audioPresets() });
    }),
  choose: (bus: string | null) => set({ bus }),
  setReplace: (replace: boolean) => set({ replace }),
  apply: (track: string | null, filters: AudioFilter[]) =>
    actions.editTimeline({ type: "applyFilters", track, filters, replace: get().replace }),
  askSave: (track: string | null) =>
    presets.ask({
      type: "name", title: "บันทึก Filter เป็น Preset", initial: "Preset เสียงของฉัน", submit: "บันทึก Preset",
      hint: "เก็บ Filter ทุกตัวของช่องนี้พร้อมค่าและลำดับ ใช้ได้กับทุกโปรเจกต์ในเครื่องนี้",
      onSubmit: (name) => change(async () => `บันทึก Preset “${(await api.saveAudioPreset(track, name)).name}” แล้ว`),
    }),
  askRename: (preset: AudioPreset) =>
    presets.ask({
      type: "name", title: "เปลี่ยนชื่อ Preset", initial: preset.name, submit: "เปลี่ยนชื่อ",
      onSubmit: (name) =>
        change(async () => {
          await api.renameAudioPreset(preset.id, name);
          return null;
        }),
    }),
  askDelete: (preset: AudioPreset) =>
    presets.ask({
      type: "confirmDelete", name: preset.name, note: "track ที่ใช้ Preset นี้ไปแล้วไม่เปลี่ยน",
      onConfirm: () =>
        change(async () => {
          await api.deleteAudioPreset(preset.id);
          return `ลบ Preset “${preset.name}” แล้ว`;
        }),
    }),
};
