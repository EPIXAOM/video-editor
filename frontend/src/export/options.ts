import type { EncoderStatus } from "../generated/EncoderStatus";
import type { Settings } from "../generated/Settings";

export interface Size {
  width: number;
  height: number;
}

const SHORT_SIDES = [2160, 1440, 1080, 720, 480];

/** ขนาดของโปรเจกต์ก่อน ตามด้วยขนาดที่เล็กลงในสัดส่วนเดิม */
export function exportSizes({ width, height }: Settings): Size[] {
  const short = Math.min(width, height);
  const even = (n: number) => Math.round(n / 2) * 2;
  const smaller = SHORT_SIDES.filter((side) => side < short).map((side) => ({
    width: even((width * side) / short),
    height: even((height * side) / short),
  }));
  return [{ width, height }, ...smaller];
}

/** การ์ดจอก่อนเพราะเร็วกว่ามาก รายการจาก Rust เรียงไว้แล้ว */
export function defaultEncoder(encoders: EncoderStatus[], codec: string): string | null {
  return encoders.find((e) => e.codec === codec && e.usable)?.name ?? null;
}

export function formatRemaining(seconds: number): string {
  if (seconds < 1) return "ใกล้เสร็จแล้ว";
  if (seconds < 60) return `อีกประมาณ ${Math.ceil(seconds)} วินาที`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `อีกประมาณ ${minutes} นาที`;
  return `อีกประมาณ ${Math.floor(minutes / 60)} ชม. ${minutes % 60} นาที`;
}
