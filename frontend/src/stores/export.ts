import { create } from "zustand";
import type { Codec } from "../generated/Codec";
import type { EncoderStatus } from "../generated/EncoderStatus";
import type { ExportFinished } from "../generated/ExportFinished";
import type { ExportProgress } from "../generated/ExportProgress";
import type { ExportSettings } from "../generated/ExportSettings";
import type { Quality } from "../generated/Quality";
import type { UserError } from "../generated/UserError";
import { api } from "../services/api";
import { toUserError } from "../services/errors";
import { player, usePlayer } from "./player";

type Step =
  | { name: "closed" }
  | { name: "settings" }
  | { name: "running"; progress: ExportProgress | null; cancelling: boolean }
  | { name: "done"; result: ExportFinished };

/** ค่าที่เลือกในหน้าต่างส่งออก คงไว้จนปิดโปรแกรม */
export interface Choice {
  codec: Codec;
  /** ลำดับใน `exportSizes` */
  size: number;
  quality: Quality;
  /** null คือให้โปรแกรมเลือก */
  encoder: string | null;
}

interface ExportStore {
  choice: Choice;
  step: Step;
  /** null ระหว่างตรวจเครื่อง */
  encoders: EncoderStatus[] | null;
  error: UserError | null;
  notice: string | null;
}

export const useExport = create<ExportStore>(() => ({
  choice: { codec: "H.264", size: 0, quality: "high", encoder: null },
  step: { name: "closed" },
  encoders: null,
  error: null,
  notice: null,
}));

const { setState: set, getState: get } = useExport;

async function loadEncoders() {
  if (get().encoders) return;
  try {
    set({ encoders: await api.checkEncoders() });
  } catch (e) {
    set({ error: toUserError(e) });
  }
}

export const exporter = {
  choose: (change: Partial<Choice>) => set({ choice: { ...get().choice, ...change } }),
  open: () => {
    if (usePlayer.getState().playing) player.pause();
    set({ step: { name: "settings" }, error: null, notice: null });
    void loadEncoders();
  },
  close: () => {
    if (get().step.name !== "running") set({ step: { name: "closed" } });
  },
  start: async (settings: Omit<ExportSettings, "output">) => {
    set({ error: null, notice: null });
    try {
      const output = await api.pickExportPath();
      if (!output) return;
      set({ step: { name: "running", progress: null, cancelling: false } });
      const result = await api.exportVideo({ ...settings, output }, (progress) => {
        const { step } = get();
        if (step.name === "running") set({ step: { ...step, progress } });
      });
      if (result) set({ step: { name: "done", result } });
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
