import { create } from "zustand";
import type { EffectPreset } from "../generated/EffectPreset";
import type { Placement } from "../generated/Placement";
import { api } from "../services/api";
import { actions, attempt, useApp } from "./app";
import { usePlayer } from "./player";

type Asking =
  | { type: "save"; clip: string; name: string; colorOnly?: boolean }
  | { type: "rename"; preset: EffectPreset }
  | { type: "delete"; preset: EffectPreset }
  /** ถามชื่อหรือยืนยันแทนหน้าจออื่น เช่น Preset เสียง */
  | { type: "name"; title: string; hint?: string; initial: string; submit: string; onSubmit: (name: string) => Promise<void> }
  | { type: "confirmDelete"; name: string; note: string; onConfirm: () => Promise<void> };

interface PresetStore {
  /** null คือยังไม่ได้อ่าน */
  presets: EffectPreset[] | null;
  /** หน้าต่างที่รอผู้ใช้ตอบ */
  asking: Asking | null;
  /** ใช้ Preset แล้วเอา Effect เดิมของคลิปออก */
  replace: boolean;
  /** จุดบนคลิปที่วาง Keyframe ของ Preset */
  placement: Placement["type"];
  /** เคลื่อนไหวรอบตำแหน่งและขนาดที่คลิปอยู่ */
  keepPlace: boolean;
}

export const usePresets = create<PresetStore>(() => ({ presets: null, asking: null, replace: true, placement: "start", keepPlace: true }));
const { setState: set, getState: get } = usePresets;

/** Preset เก็บในเครื่อง ไม่ใช่ในโปรเจกต์ จึงไม่อยู่ใน Undo */
async function change(work: () => Promise<string | null>) {
  await attempt(async () => {
    const notice = await work();
    set({ presets: await api.effectPresets() });
    if (notice) useApp.setState({ notice });
  });
}

export const isMoving = (preset: EffectPreset) => Object.keys(preset.motion?.params ?? {}).length > 0;

/** มีแต่ Color จึงใช้ในหน้า Color ได้โดยไม่แตะ Effect อื่น */
export const isColorPreset = (preset: EffectPreset) => preset.effects.length > 0 && !isMoving(preset) && preset.effects.every((e) => e.kind === "grade");

export const presets = {
  applyColor: (preset: EffectPreset, clips: string[]) =>
    actions.editTimeline({ type: "applyGrade", clips, effects: preset.effects }),
  load: () => change(async () => null),
  ask: (asking: Asking | null) => set({ asking }),
  setReplace: (replace: boolean) => set({ replace }),
  setPlacement: (placement: Placement["type"]) => set({ placement }),
  setKeepPlace: (keepPlace: boolean) => set({ keepPlace }),
  save: (clip: string, name: string, colorOnly: boolean) =>
    change(async () => `บันทึก Preset “${(await api.savePreset(clip, name, colorOnly)).name}” แล้ว`),
  rename: (id: string, name: string) =>
    change(async () => {
      await api.renamePreset(id, name);
      return null;
    }),
  duplicate: (id: string) => change(async () => `ทำสำเนาเป็น “${(await api.duplicatePreset(id)).name}” แล้ว`),
  remove: (preset: EffectPreset) =>
    change(async () => {
      await api.deletePreset(preset.id);
      return `ลบ Preset “${preset.name}” แล้ว`;
    }),
  export: (id: string) =>
    change(async () => {
      const path = await api.exportPreset(id);
      return path && `ส่งออก Preset แล้วที่ ${path}`;
    }),
  import: () =>
    change(async () => {
      const preset = await api.importPreset();
      if (!preset) return null;
      const elsewhere = useApp.getState().workspace === "color" && !isColorPreset(preset);
      return `นำเข้า Preset “${preset.name}” แล้ว${elsewhere ? " มี Effect อื่นด้วย จึงอยู่ในหน้า Effects" : ""}`;
    }),
  apply: (preset: EffectPreset, clips: string[]) => {
    const { replace, placement: type, keepPlace } = get();
    const placement: Placement = type === "playhead" ? { type, frame: usePlayer.getState().frame } : { type };
    return actions.editTimeline({
      type: "applyEffects", clips, effects: preset.effects, replace, placement, keepPlace, ...(preset.motion ? { motion: preset.motion } : {}),
    });
  },
};
