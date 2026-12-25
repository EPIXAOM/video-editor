import type { ExportField } from "../generated/ExportField";
import type { ExportPreset } from "../generated/ExportPreset";

/** ชื่อ Preset ที่แปลว่าปรับค่าเอง ตรงกับ `CUSTOM` ใน Rust */
export const CUSTOM = "กำหนดเอง";

/** ใช้แยก Preset ในรายการ ของที่มากับโปรแกรมไม่มี id และชื่อไม่ซ้ำกัน */
export const presetKey = (preset: ExportPreset) => preset.id ?? preset.name;

/** ค่าของตัวเลือกเป็นข้อความสำหรับ <select> */
export const optionKey = (value: unknown) => (typeof value === "string" ? value : JSON.stringify(value));

/** ค่าที่ตรงกับข้อความที่เลือกใน <select> */
export const valueOf = (field: ExportField, key: string) => field.choices.find((c) => optionKey(c.value) === key)?.value;

export const formatBitrate = (bits: number) => `${(bits / 1e6).toFixed(bits < 1e7 ? 1 : 0)} Mbps`;

export function formatRemaining(seconds: number): string {
  if (seconds < 1) return "ใกล้เสร็จแล้ว";
  if (seconds < 60) return `อีกประมาณ ${Math.ceil(seconds)} วินาที`;
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `อีกประมาณ ${minutes} นาที`;
  return `อีกประมาณ ${Math.floor(minutes / 60)} ชม. ${minutes % 60} นาที`;
}
