import { create } from "zustand";
import { api } from "../services/api";
import { setWorkspace, useApp } from "./app";

export type ColorTab = "basic" | "wheels" | "curves" | "hue" | "more" | "presets";
/** off: ภาพที่ปรับแล้ว, before: ภาพก่อนปรับทั้งจอ, split: ซ้ายก่อน ขวาหลัง */
export type Compare = "off" | "before" | "split";

interface ColorStore {
  tab: ColorTab;
  /** Color ที่กำลังปรับเมื่อคลิปมีหลายชุด null คือชุดแรก */
  node: string | null;
  compare: Compare;
  /** ตำแหน่งเส้นแบ่งจากซ้าย 0 ถึง 1 */
  split: number;
}

export const useColor = create<ColorStore>(() => ({ tab: "basic", node: null, compare: "off", split: 0.5 }));
const { setState: set, getState: get } = useColor;

function sendCompare() {
  const { compare, split } = get();
  api.setCompare(compare === "off" ? 0 : compare === "before" ? 1 : split).catch(() => {});
}

export const color = {
  setTab: (tab: ColorTab) => set({ tab }),
  pick: (node: string | null) => set({ node }),
  /** เปิดหน้า Color เพื่อปรับชุดนี้ */
  open: (node: string) => {
    set({ node });
    setWorkspace("color");
  },
  setCompare: (compare: Compare) => {
    set({ compare });
    sendCompare();
  },
  setSplit: (split: number) => {
    set({ split: Math.min(0.99, Math.max(0.01, split)) });
    sendCompare();
  },
};

// การเทียบเป็นของหน้า Color ออกจากหน้าหรือปิดโปรเจกต์แล้วจอต้องกลับเป็นภาพจริง
useApp.subscribe((s) => {
  if (get().compare !== "off" && (s.workspace !== "color" || !s.view)) color.setCompare("off");
});
