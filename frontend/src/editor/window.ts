import { type RefObject, useEffect, useState } from "react";

/** ช่องว่างระหว่างภาพ ต้องตรงกับ gap-3 */
const GAP = 12;
const MIN_WIDTH = 128;
const LIST_ROW = 52;
/** กรอบ ชื่อ และรายละเอียดใต้ภาพ */
const CAPTION = 56;
const FRAME = 12;
const EXTRA_ROWS = 3;

export interface Layout {
  columns: number;
  /** ความสูงหนึ่งแถว ไม่รวมช่องว่าง */
  row: number;
  gap: number;
}

export function layoutFor(kind: "grid" | "list", width: number): Layout {
  if (kind === "list") return { columns: 1, row: LIST_ROW, gap: 0 };
  const columns = Math.max(1, Math.floor((width + GAP) / (MIN_WIDTH + GAP)));
  const item = (width - GAP * (columns - 1)) / columns;
  return { columns, row: Math.round(((item - FRAME) * 9) / 16) + CAPTION, gap: GAP };
}

/** รายการที่ต้องวาดจริง และที่ว่างแทนรายการที่ไม่ได้วาด */
export function visibleRange({ columns, row, gap }: Layout, count: number, top: number, height: number) {
  const step = row + gap;
  const rows = Math.ceil(count / columns);
  const first = Math.max(0, Math.min(rows - 1, Math.floor(top / step)) - EXTRA_ROWS);
  const last = Math.min(rows, Math.ceil((top + height) / step) + EXTRA_ROWS);
  return {
    from: first * columns,
    to: Math.min(count, last * columns),
    before: first * step,
    after: Math.max(0, rows - last) * step,
  };
}

export function useScrollBox(box: RefObject<HTMLElement | null>, padding: number) {
  const [view, setView] = useState({ top: 0, width: 0, height: 0 });
  useEffect(() => {
    const element = box.current;
    if (!element) return;
    const read = () =>
      setView({ top: element.scrollTop, width: element.clientWidth - padding * 2, height: element.clientHeight });
    const observer = new ResizeObserver(read);
    observer.observe(element);
    element.addEventListener("scroll", read, { passive: true });
    return () => {
      observer.disconnect();
      element.removeEventListener("scroll", read);
    };
  }, [box, padding]);
  return view;
}
