import type { MediaRef } from "../generated/MediaRef";
import { fileName, formatFrameRate, TICKS_PER_SECOND } from "../services/format";

export type SortKey = "added" | "name" | "duration" | "kind";

const collator = new Intl.Collator("th", { numeric: true, sensitivity: "base" });
const byName = (a: MediaRef, b: MediaRef) => collator.compare(fileName(a.path), fileName(b.path));
const KIND_ORDER = { video: 0, image: 1, audio: 2 };

const COMPARE: Record<Exclude<SortKey, "added">, (a: MediaRef, b: MediaRef) => number> = {
  name: byName,
  duration: (a, b) => (b.info.duration ?? 0) - (a.info.duration ?? 0) || byName(a, b),
  kind: (a, b) => KIND_ORDER[a.info.kind] - KIND_ORDER[b.info.kind] || byName(a, b),
};

/** ค่าว่างคือไม่กรอง */
export interface Filter {
  kind: string;
  length: string;
  size: string;
  rate: string;
}
export const NO_FILTER: Filter = { kind: "", length: "", size: "", rate: "" };

const SECONDS: Record<string, [number, number]> = { s: [0, 10], m: [10, 60], l: [60, 600], xl: [600, Infinity] };
/** ใช้ด้านสั้น วิดีโอแนวตั้งจึงนับเหมือนแนวนอน */
const PIXELS: Record<string, [number, number]> = {
  sd: [0, 720], hd: [720, 1080], fhd: [1080, Infinity], uhd: [2160, Infinity],
};

function matches({ info }: MediaRef, filter: Filter): boolean {
  const { video, duration } = info;
  if (filter.kind && info.kind !== filter.kind) return false;
  const length = SECONDS[filter.length];
  if (length) {
    if (duration === null) return false;
    const seconds = duration / TICKS_PER_SECOND;
    // 10 วินาทีพอดีอยู่ในกลุ่ม "ไม่เกิน 10 วินาที"
    if (seconds > length[1] || (seconds <= length[0] && length[0] > 0)) return false;
  }
  const size = PIXELS[filter.size];
  if (size) {
    const side = video ? Math.min(video.width, video.height) : -1;
    if (side < size[0] || side >= size[1]) return false;
  }
  const rate = info.kind === "video" && video?.frameRate ? formatFrameRate(video.frameRate) : "";
  return !filter.rate || rate === filter.rate;
}

export function visibleMedia(media: MediaRef[], search: string, sort: SortKey, filter = NO_FILTER): MediaRef[] {
  const wanted = search.trim().toLocaleLowerCase();
  const found = media.filter((m) => fileName(m.path).toLocaleLowerCase().includes(wanted) && matches(m, filter));
  return sort === "added" ? found : found.sort(COMPARE[sort]);
}

/** การเลือกแบบ Explorer: คลิก, Ctrl+คลิก สลับ, Shift+คลิก เป็นช่วง */
export function nextSelection(
  order: string[],
  current: ReadonlySet<string>,
  anchor: string | null,
  id: string,
  keys: { ctrl: boolean; shift: boolean },
): Set<string> {
  const from = anchor === null ? -1 : order.indexOf(anchor);
  if (keys.shift && from >= 0) {
    const to = order.indexOf(id);
    return new Set(order.slice(Math.min(from, to), Math.max(from, to) + 1));
  }
  if (!keys.ctrl) return new Set([id]);
  const next = new Set(current);
  if (!next.delete(id)) next.add(id);
  return next;
}
