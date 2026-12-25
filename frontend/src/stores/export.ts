import { create } from "zustand";
import { CUSTOM, presetKey, valueOf } from "../export/options";
import type { ExportField } from "../generated/ExportField";
import type { ExportFinished } from "../generated/ExportFinished";
import type { ExportOptions } from "../generated/ExportOptions";
import type { ExportPlan } from "../generated/ExportPlan";
import type { ExportPreset } from "../generated/ExportPreset";
import type { ExportProgress } from "../generated/ExportProgress";
import type { ExportRange } from "../generated/ExportRange";
import type { UserError } from "../generated/UserError";
import { api } from "../services/api";
import { toUserError } from "../services/errors";
import { player, usePlayer } from "./player";
import { presets } from "./presets";

type Step =
  | { name: "closed" }
  | { name: "settings" }
  | { name: "running"; progress: ExportProgress | null; cancelling: boolean; soundOnly: boolean }
  | { name: "done"; result: ExportFinished; soundOnly: boolean };

/** ค่าของช่อง "ช่วง" นอกจาก id ของ Marker */
export const WHOLE = "all";
export const OWN_RANGE = "custom";

interface ExportStore {
  /** ค่าที่ผู้ใช้เลือก คงไว้จนปิดโปรแกรม null จนกว่าจะอ่าน Preset ครั้งแรก */
  request: ExportOptions | null;
  /** ค่าที่ทำได้จริงของ `request` คำนวณใน Rust */
  plan: ExportPlan | null;
  presets: ExportPreset[];
  /** `presetKey` ของ Preset ที่ใช้อยู่ */
  preset: string;
  /** ช่วงที่ส่งออก null คือทั้ง Timeline เริ่มใหม่ทุกครั้งที่เปิดหน้าต่าง จะได้ไม่เผลอส่งออกไม่ครบ */
  range: ExportRange | null;
  /** `WHOLE`, `OWN_RANGE` หรือ id ของ Marker */
  rangeOf: string;
  step: Step;
  /** เปิด "ตั้งค่าละเอียด" ค้างไว้ */
  detailed: boolean;
  /** ตรวจเครื่องเสร็จแล้ว */
  checked: boolean;
  error: UserError | null;
  notice: string | null;
}

export const useExport = create<ExportStore>(() => ({
  request: null,
  plan: null,
  presets: [],
  preset: CUSTOM,
  range: null,
  rangeOf: WHOLE,
  step: { name: "closed" },
  detailed: false,
  checked: false,
  error: null,
  notice: null,
}));

const { setState: set, getState: get } = useExport;

/** ทำงานแล้วแสดงข้อผิดพลาดในหน้าต่างส่งออก ข้อความที่คืนมาจะแสดงให้ผู้ใช้ */
async function attempt(work: () => Promise<string | null | void>) {
  set({ error: null, notice: null });
  try {
    set({ notice: (await work()) ?? null });
  } catch (e) {
    set({ error: toUserError(e) });
  }
}

async function replan() {
  const { request, range } = get();
  if (!request) return;
  const plan = await api.exportPlan(request, range);
  // ผู้ใช้อาจเปลี่ยนค่าไปแล้วระหว่างรอ
  if (get().request === request && get().range === range) set({ plan });
}

async function prepare() {
  const list = await api.exportPresets();
  const first = list.find((p) => p.name === CUSTOM);
  set({ presets: list, request: get().request ?? first?.options ?? null });
  await replan();
  if (get().checked) return;
  await api.checkEncoders();
  set({ checked: true });
  await replan();
}

const savePreset = async (name: string, options: ExportOptions) => {
  const saved = await api.saveExportPreset(name, options);
  set({ presets: await api.exportPresets(), request: saved.options, preset: presetKey(saved) });
  await replan();
  return saved.name;
};

export const exporter = {
  change: (change: Partial<ExportOptions>) => {
    const { request } = get();
    if (!request) return;
    set({ request: { ...request, ...change }, preset: CUSTOM });
    void attempt(replan);
  },
  setRange: (rangeOf: string, range: ExportRange | null) => {
    set({ rangeOf, range });
    void attempt(replan);
  },
  /** เลือกตัวเลือกจากรายการใน `plan` */
  pick: (field: ExportField, key: string) => {
    const value = valueOf(field, key);
    const bitrate = get().plan?.bitrate;
    // เริ่มกำหนดเองจากค่าที่ใช้อยู่ ขนาดไฟล์จึงไม่กระโดด
    const start = value === "custom" && bitrate ? { videoKbps: Math.min(400_000, Math.round(bitrate / 1000)) } : {};
    exporter.change({ [field.key]: value, ...start });
  },
  usePreset: (key: string) => {
    const preset = get().presets.find((p) => presetKey(p) === key);
    if (!preset) return;
    // "กำหนดเอง" คือแก้ต่อจากค่าที่เห็นอยู่ ไม่ใช่เริ่มใหม่
    set({ preset: key, request: key === CUSTOM ? get().request : preset.options });
    void attempt(replan);
  },
  askSave: () => {
    const { plan } = get();
    if (!plan) return;
    presets.ask({
      type: "name", title: "บันทึก Preset การส่งออก", hint: "เก็บทุกค่าที่เห็นอยู่ ใช้ได้กับทุกโปรเจกต์ในเครื่องนี้",
      initial: "Preset ใหม่", submit: "บันทึก Preset",
      onSubmit: (name) => attempt(async () => `บันทึก Preset “${await savePreset(name, plan.options)}” แล้ว`),
    });
  },
  askRename: (preset: ExportPreset) => {
    const { id } = preset;
    if (!id) return;
    presets.ask({
      type: "name", title: "เปลี่ยนชื่อ Preset", initial: preset.name, submit: "เปลี่ยนชื่อ",
      onSubmit: (name) =>
        attempt(async () => {
          await api.renameExportPreset(id, name);
          set({ presets: await api.exportPresets() });
        }),
    });
  },
  askDelete: (preset: ExportPreset) => {
    const { id } = preset;
    if (!id) return;
    presets.ask({
      type: "confirmDelete", name: preset.name, note: "วิดีโอที่ส่งออกไปแล้วไม่เปลี่ยน",
      onConfirm: () =>
        attempt(async () => {
          await api.deleteExportPreset(id);
          set({ presets: await api.exportPresets(), preset: CUSTOM });
          return `ลบ Preset “${preset.name}” แล้ว`;
        }),
    });
  },
  duplicate: (preset: ExportPreset) =>
    attempt(async () => `ทำสำเนาเป็น “${await savePreset(preset.name, preset.options)}” แล้ว`),
  writePreset: (preset: ExportPreset) =>
    attempt(async () => {
      const path = await api.writeExportPreset(preset.name, preset.options);
      return path && `เก็บ Preset เป็นไฟล์แล้วที่ ${path}`;
    }),
  importPreset: () =>
    attempt(async () => {
      const preset = await api.importExportPreset();
      if (!preset) return null;
      set({ presets: await api.exportPresets(), request: preset.options, preset: presetKey(preset) });
      await replan();
      return `นำเข้า Preset “${preset.name}” แล้ว`;
    }),
  /** `range` คือช่วงของ Marker ที่สั่งส่งออก */
  open: (range: ExportRange | null = null, rangeOf = range ? OWN_RANGE : WHOLE) => {
    if (usePlayer.getState().playing) player.pause();
    set({ step: { name: "settings" }, range, rangeOf });
    void attempt(prepare);
  },
  close: () => {
    if (get().step.name !== "running") set({ step: { name: "closed" } });
  },
  start: async () => {
    set({ error: null, notice: null });
    try {
      const { request, range } = get();
      if (!request) return;
      const { options, encoder, soundOnly } = await api.exportPlan(request, range);
      if (!encoder && !soundOnly) return;
      const output = await api.pickExportPath(options.container);
      if (!output) return;
      set({ step: { name: "running", progress: null, cancelling: false, soundOnly } });
      const result = await api.exportVideo({ options, encoder: encoder ?? "", output, ...(range ? { range } : {}) }, (progress) => {
        const { step } = get();
        if (step.name === "running") set({ step: { ...step, progress } });
      });
      if (result) set({ step: { name: "done", result, soundOnly } });
      else set({ step: { name: "settings" }, notice: "ยกเลิกแล้ว ไม่มีไฟล์ถูกสร้างหรือแก้ไข" });
    } catch (e) {
      set({ step: { name: "settings" }, error: toUserError(e) });
    }
  },
  cancel: () => {
    const { step } = get();
    if (step.name !== "running") return;
    set({ step: { ...step, cancelling: true } });
    api.cancelExport().catch((e: unknown) => set({ error: toUserError(e) }));
  },
  show: (play: boolean) => {
    api.showExport(play).catch((e: unknown) => set({ error: toUserError(e) }));
  },
};
