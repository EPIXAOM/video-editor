import { create } from "zustand";
import type { PasteItem } from "../generated/PasteItem";
import { MAX_SCALE, MIN_SCALE } from "../timeline/geometry";
import { timelineEnd, usePlayer } from "./player";

interface TimelineStore {
  /** พิกเซลต่อเฟรม */
  scale: number;
  snapping: boolean;
  /** ไฟล์ที่กำลังลากจากรายการสื่อ พร้อมตำแหน่งเมาส์ */
  mediaDrag: { ids: string[]; folders: number; x: number; y: number; /** โฟลเดอร์ใต้เมาส์ "" คือชั้นนอกสุด */ over: string | null } | null;
  /** ความสูงของ track ที่ผู้ใช้ปรับ เป็นพิกเซล */
  heights: Record<string, number>;
  /** track ที่คลิกขวาล่าสุด ใช้กับคำสั่งในเมนู */
  menuTrack: string | null;
  /** track ที่กำลังพิมพ์ชื่อใหม่ */
  editingTrack: string | null;
  /** คลิปที่คัดลอกไว้ อยู่ได้ข้ามโปรเจกต์ถ้าโปรเจกต์นั้นมี track และไฟล์เดียวกัน */
  clipboard: PasteItem[];
}

const HEIGHTS_KEY = "ve.trackHeights";
export const TRACK_HEIGHT = { visual: 64, audio: 48, min: 32, max: 160 };

function savedHeights(): Record<string, number> {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(HEIGHTS_KEY) ?? "{}");
    return typeof value === "object" && value !== null ? (value as Record<string, number>) : {};
  } catch {
    return {};
  }
}

export const useTimeline = create<TimelineStore>(() => ({
  scale: 3,
  snapping: true,
  mediaDrag: null,
  heights: savedHeights(),
  menuTrack: null,
  editingTrack: null,
  clipboard: [],
}));

const { setState: set, getState: get } = useTimeline;

/** กล่องที่เลื่อนได้ของ Timeline ขอบซ้ายคือเฟรม 0 เมื่อ scrollLeft เป็น 0 */
let scroller: HTMLElement | null = null;
export const setScroller = (element: HTMLElement | null) => {
  scroller = element;
};

export function frameAtX(clientX: number): number {
  if (!scroller) return 0;
  const x = clientX - scroller.getBoundingClientRect().left + scroller.scrollLeft;
  return Math.max(0, Math.round(x / get().scale));
}

export function isOverTimeline(x: number, y: number): boolean {
  const box = scroller?.getBoundingClientRect();
  return !!box && x >= box.left && x < box.right && y >= box.top && y < box.bottom;
}

/** track ใต้ตำแหน่งนี้ ถ้ามี */
export function trackAt(x: number, y: number): string | null {
  const lane = document.elementsFromPoint(x, y).find((e) => e instanceof HTMLElement && e.dataset.track);
  return (lane as HTMLElement | undefined)?.dataset.track ?? null;
}

export function trackHeight(id: string, kind: "visual" | "audio"): number {
  return get().heights[id] ?? TRACK_HEIGHT[kind];
}

export function setTrackHeight(id: string, height: number) {
  const value = Math.round(Math.max(TRACK_HEIGHT.min, Math.min(TRACK_HEIGHT.max, height)));
  const heights = { ...get().heights, [id]: value };
  set({ heights });
  localStorage.setItem(HEIGHTS_KEY, JSON.stringify(heights));
}

/** เปลี่ยนขนาดโดยให้เฟรมที่ `anchor` อยู่ที่เดิมบนจอ */
export function zoomTo(scale: number, anchor = usePlayer.getState().frame) {
  if (!scroller) return;
  const next = Math.max(MIN_SCALE, Math.min(MAX_SCALE, scale));
  let offset = anchor * get().scale - scroller.scrollLeft;
  if (offset < 0 || offset > scroller.clientWidth) offset = scroller.clientWidth / 2;
  set({ scale: next });
  const element = scroller;
  // รอให้ความกว้างใหม่ถูกวาดก่อน ไม่อย่างนั้น scrollLeft จะถูกจำกัดด้วยความกว้างเดิม
  requestAnimationFrame(() => {
    element.scrollLeft = anchor * next - offset;
  });
}

export const timelineView = {
  zoomBy: (factor: number, anchor?: number) => zoomTo(get().scale * factor, anchor),
  fit: () => {
    const end = timelineEnd();
    if (scroller && end > 0) zoomTo((scroller.clientWidth - 24) / end, 0);
  },
  toggleSnapping: () => set({ snapping: !get().snapping }),
};
