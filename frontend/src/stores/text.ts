import { useEffect, useState } from "react";
import { create } from "zustand";
import type { FontFamily } from "../generated/FontFamily";
import type { Text } from "../generated/Text";
import type { TextBox } from "../generated/TextBox";
import type { Title } from "../generated/Title";
import { api } from "../services/api";
import { actions, attempt, useApp } from "./app";
import { player, usePlayer } from "./player";
import { presets } from "./presets";

interface TextStore {
  /** null คือยังไม่ได้อ่าน */
  fonts: FontFamily[] | null;
  /** แบบสำเร็จรูปและของผู้ใช้ ปรับขนาดเข้ากับโปรเจกต์แล้ว */
  titles: Title[] | null;
}

export const useText = create<TextStore>(() => ({ fonts: null, titles: null }));

/** ฟอนต์ที่ใช้เมื่อฟอนต์ที่เลือกไม่มีในเครื่อง ตรงกับ crates/core/src/text.rs */
export const FALLBACK_FONT = "Leelawadee UI";

async function changeTitles(work: () => Promise<string | null>) {
  await attempt(async () => {
    const notice = await work();
    useText.setState({ titles: await api.titles() });
    if (notice) useApp.setState({ notice });
  });
}

export const texts = {
  loadFonts: () => attemptQuietly(async () => useText.setState({ fonts: await api.fontFamilies() })),
  loadTitles: () => attemptQuietly(async () => useText.setState({ titles: await api.titles() })),

  /** วางข้อความที่ Playhead แล้วเลือกไว้พร้อมพิมพ์ */
  add: async (title: Pick<Title, "text" | "x" | "y">) => {
    const ids = () => new Set(useApp.getState().view?.project.tracks.flatMap((t) => t.clips.map((c) => c.id)));
    const before = ids();
    const at = usePlayer.getState().frame;
    const { text, x, y } = title;
    await actions.editTimeline({ type: "addText", text, x, y, at });
    const added = [...ids()].find((id) => !before.has(id));
    if (!added) return;
    useApp.setState({ clips: new Set([added]), selection: new Set(), anchor: null });
    // ที่เฟรมแรกข้อความยังจางหรือยังไม่ได้พิมพ์ จึงเลื่อนไปที่ที่เห็นครบ
    if (text.enter !== "none") player.seek(at + text.enterDuration);
    texts.focus();
  },
  addPlain: () =>
    attempt(async () => {
      const [first] = await api.titles();
      if (!first) return;
      const plain = { ...first.text, content: "ข้อความ", bold: false, enter: "none", exit: "none", shadowOpacity: 0 } as const;
      await texts.add({ text: { ...plain, size: Math.round(first.text.size / 2) }, x: 0, y: 0 });
    }),
  apply: (title: Title, clips: string[]) => {
    const { text, x, y } = title;
    return actions.editTimeline({ type: "applyTitle", clips, text, x, y });
  },
  /** ให้พิมพ์ทับข้อความของคลิปที่เลือกได้ทันที */
  focus: () => {
    useApp.setState({ textTab: "text" });
    requestAnimationFrame(() => {
      const field = document.querySelector<HTMLTextAreaElement>("textarea[data-text-content]");
      field?.focus();
      field?.select();
    });
  },

  askSave: (clip: string) =>
    presets.ask({
      type: "name", title: "บันทึกเป็นแบบข้อความ", initial: "แบบของฉัน", submit: "บันทึก",
      hint: "เก็บข้อความ รูปแบบ ตำแหน่ง และ Animation ใช้ได้กับทุกโปรเจกต์ในเครื่องนี้",
      onSubmit: (name) => changeTitles(async () => `บันทึกแบบข้อความ “${await api.saveTitle(clip, name)}” แล้ว`),
    }),
  askRename: ({ id, name }: Title) =>
    id && presets.ask({
      type: "name", title: "เปลี่ยนชื่อแบบข้อความ", initial: name, submit: "เปลี่ยนชื่อ",
      onSubmit: (next) => changeTitles(() => api.renameTitle(id, next).then(() => null)),
    }),
  askDelete: ({ id, name }: Title) =>
    id && presets.ask({
      type: "confirmDelete", name, note: "ข้อความที่ใช้แบบนี้ไปแล้วไม่เปลี่ยน",
      onConfirm: () => changeTitles(() => api.deleteTitle(id).then(() => `ลบแบบข้อความ “${name}” แล้ว`)),
    }),
};

/** โหลดเบื้องหลัง ไม่ลบข้อความแจ้งที่ผู้ใช้กำลังอ่าน */
async function attemptQuietly(work: () => Promise<void>) {
  try {
    await work();
  } catch (e) {
    actions.fail(e);
  }
}

/** กรอบของข้อความจาก Rust ระหว่างรอค่าใหม่คืนค่าเดิม null คือยังไม่รู้ */
export function useTextBox(text: Text | undefined): TextBox | null {
  const [box, setBox] = useState<TextBox | null>(null);
  const settings = useApp((s) => s.view?.project.settings);
  // Animation ไม่เปลี่ยนกรอบ
  const shape = text && JSON.stringify({ ...text, enter: "none", exit: "none", enterDuration: 1, exitDuration: 1 });
  const size = `${settings?.width}x${settings?.height}`;
  useEffect(() => {
    if (!shape) return;
    let active = true;
    api.measureText(JSON.parse(shape) as Text).then((b) => active && setBox(b), () => active && setBox(null));
    return () => {
      active = false;
    };
  }, [shape, size]);
  return shape ? box : null;
}
