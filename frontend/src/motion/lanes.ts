// ค่าที่ขยับได้ของคลิปหนึ่งคลิป เรียงเป็นแถวในแผง Keyframe

import type { Clip } from "../generated/Clip";
import type { KeyRef } from "../generated/KeyRef";
import type { KeyTarget } from "../generated/KeyTarget";
import type { Motion } from "../generated/Motion";
import type { Param } from "../generated/Param";
import type { ParamKind } from "../generated/ParamKind";
import { animated, paramAt, transformOf } from "../keyframes";
import type { ParamBinding } from "../editor/ParamRow";

export interface Lane {
  id: string;
  target: KeyTarget;
  binding: ParamBinding;
}
export interface LaneGroup {
  id: string;
  title: string;
  lanes: Lane[];
}

export const MAIN: ParamKind[] = ["x", "y", "scale", "rotation", "opacity"];
export const CROPS: ParamKind[] = ["cropLeft", "cropTop", "cropRight", "cropBottom"];

/** Keyframe ของแถวที่อยู่ในคลิป ตัวที่ถูกตัดออกไปแล้วยังเก็บไว้แต่แก้จากแผงนี้ไม่ได้ */
export const keysIn = (param: Param, duration: number) => (param.keyframes ?? []).filter((k) => k.frame >= 0 && k.frame < duration);

export const keyId = (lane: string, frame: number) => `${lane}@${frame}`;

export function refsOf(lanes: Lane[], duration: number, chosen: ReadonlySet<string>): KeyRef[] {
  return lanes.flatMap((lane) =>
    keysIn(lane.binding.param, duration).filter((k) => chosen.has(keyId(lane.id, k.frame))).map((k) => ({ target: lane.target, frame: k.frame })));
}

/** เลื่อนได้เท่าไรโดยทุกตัวยังอยู่ในคลิป ตรงกับ `move_keys` ใน motion.rs */
export function clampMove(frames: number[], by: number, duration: number): number {
  if (frames.length === 0) return 0;
  return Math.max(-Math.min(...frames), Math.min(duration - 1 - Math.max(...frames), by));
}

/** เส้นกราฟของค่าตลอดคลิป พร้อมช่วงค่าที่แสดง */
export function graphOf(param: Param, duration: number, samples = 300) {
  const last = duration - 1;
  const step = Math.max(1, last / samples);
  const frames: number[] = [];
  for (let f = 0; f < last; f += step) frames.push(Math.round(f));
  // จุดที่ค่ากระโดดหรือหักต้องอยู่ในเส้นพอดี
  for (const k of keysIn(param, duration)) frames.push(Math.max(0, k.frame - 1), k.frame);
  frames.push(last);
  const points = [...new Set(frames)].sort((a, b) => a - b).map((frame) => ({ frame, value: paramAt(param, frame) }));
  const values = points.map((p) => p.value);
  const [low, high] = [Math.min(...values), Math.max(...values)];
  const margin = high > low ? (high - low) * 0.1 : Math.max(1, Math.abs(high) * 0.1);
  return { points, low: low - margin, high: high + margin };
}

const MOTION_LABELS: [ParamKind[], string][] = [
  [["x", "y"], "ตำแหน่ง"], [["scale"], "ขนาด"], [["rotation"], "หมุน"], [["opacity"], "ความทึบ"], [CROPS, "ตัดขอบ"],
];

/** สรุปสิ่งที่การเคลื่อนไหวขยับ เช่น “ตำแหน่ง ขนาด” */
export const motionLabels = (motion: Pick<Motion, "params"> | undefined): string[] =>
  MOTION_LABELS.filter(([kinds]) => kinds.some((k) => motion?.params[k])).map(([, label]) => label);

/** มีอะไรให้เก็บเป็น Preset: Effect หรือค่าภาพที่มี Keyframe */
export function savableParts(clip: Clip | undefined): { effects: number; motion: string[] } {
  if (!clip) return { effects: 0, motion: [] };
  const transform = transformOf(clip);
  const moving = [...MAIN, ...CROPS].filter((k) => animated(transform[k]));
  return { effects: clip.effects?.length ?? 0, motion: motionLabels({ params: Object.fromEntries(moving.map((k) => [k, transform[k]])) }) };
}
