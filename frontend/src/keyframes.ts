// ค่าภาพของคลิป ณ เฟรมหนึ่ง คิดแบบเดียวกับ crates/core/src/transform.rs
// ใช้แสดงค่าใน Inspector และกรอบบน Monitor ส่วนภาพจริงคิดใน Rust

import type { Clip } from "./generated/Clip";
import type { Interpolation } from "./generated/Interpolation";
import type { Keyframe } from "./generated/Keyframe";
import type { Param } from "./generated/Param";
import type { ParamKind } from "./generated/ParamKind";
import type { Transform } from "./generated/Transform";

export interface ParamInfo {
  kind: ParamKind;
  label: string;
  unit: string;
  min: number;
  max: number;
  /** ค่าที่เพิ่มต่อการลากหนึ่งพิกเซล */
  drag: number;
  initial: number;
}

export const PARAMS: Record<ParamKind, ParamInfo> = {
  x: { kind: "x", label: "แนวนอน", unit: "px", min: -100_000, max: 100_000, drag: 1, initial: 0 },
  y: { kind: "y", label: "แนวตั้ง", unit: "px", min: -100_000, max: 100_000, drag: 1, initial: 0 },
  scale: { kind: "scale", label: "ขนาด", unit: "%", min: 0, max: 1000, drag: 0.5, initial: 100 },
  rotation: { kind: "rotation", label: "หมุน", unit: "°", min: -36_000, max: 36_000, drag: 0.5, initial: 0 },
  opacity: { kind: "opacity", label: "ความทึบ", unit: "%", min: 0, max: 100, drag: 0.5, initial: 100 },
  cropLeft: { kind: "cropLeft", label: "ซ้าย", unit: "%", min: 0, max: 99, drag: 0.25, initial: 0 },
  cropTop: { kind: "cropTop", label: "บน", unit: "%", min: 0, max: 99, drag: 0.25, initial: 0 },
  cropRight: { kind: "cropRight", label: "ขวา", unit: "%", min: 0, max: 99, drag: 0.25, initial: 0 },
  cropBottom: { kind: "cropBottom", label: "ล่าง", unit: "%", min: 0, max: 99, drag: 0.25, initial: 0 },
};

export const PARAM_KINDS = Object.keys(PARAMS) as ParamKind[];

export const INTERPOLATIONS: { type: Interpolation["type"]; label: string }[] = [
  { type: "linear", label: "คงที่ (Linear)" },
  { type: "easeIn", label: "ค่อยๆ เริ่ม (Ease In)" },
  { type: "easeOut", label: "ค่อยๆ หยุด (Ease Out)" },
  { type: "easeInOut", label: "ค่อยๆ เริ่มและหยุด (Ease In Out)" },
  { type: "bezier", label: "กำหนดเส้นโค้งเอง (Bezier)" },
  { type: "hold", label: "ค้างค่า แล้วกระโดด (Hold)" },
];

export function transformOf(clip: Clip): Transform {
  const t = clip.transform;
  const param = (kind: ParamKind): Param => t?.[kind] ?? { value: PARAMS[kind].initial };
  return {
    x: param("x"), y: param("y"), scale: param("scale"), rotation: param("rotation"), opacity: param("opacity"),
    cropLeft: param("cropLeft"), cropTop: param("cropTop"), cropRight: param("cropRight"), cropBottom: param("cropBottom"),
  };
}

function cubicBezier(x1: number, y1: number, x2: number, y2: number, t: number): number {
  const cx1 = Math.min(1, Math.max(0, x1));
  const cx2 = Math.min(1, Math.max(0, x2));
  const curve = (a: number, b: number, s: number) => 3 * a * s * (1 - s) ** 2 + 3 * b * s * s * (1 - s) + s ** 3;
  let low = 0;
  let high = 1;
  for (let i = 0; i < 60; i++) {
    const mid = (low + high) / 2;
    if (curve(cx1, cx2, mid) < t) low = mid;
    else high = mid;
  }
  return curve(y1, y2, (low + high) / 2);
}

export function progress(interpolation: Interpolation, t: number): number {
  const at = Math.min(1, Math.max(0, t));
  switch (interpolation.type) {
    case "linear": return at;
    case "easeIn": return cubicBezier(0.42, 0, 1, 1, at);
    case "easeOut": return cubicBezier(0, 0, 0.58, 1, at);
    case "easeInOut": return cubicBezier(0.42, 0, 0.58, 1, at);
    case "bezier": return cubicBezier(interpolation.x1, interpolation.y1, interpolation.x2, interpolation.y2, at);
    case "hold": return at >= 1 ? 1 : 0;
  }
}

/** ค่า ณ `frame` นับจากต้นคลิป */
export function paramAt(param: Param, frame: number): number {
  const keys = param.keyframes ?? [];
  const first = keys[0];
  if (!first) return param.value;
  const after = keys.findIndex((k) => k.frame > frame);
  if (after === 0) return first.value;
  const from = keys[(after === -1 ? keys.length : after) - 1] as Keyframe;
  const to = after === -1 ? undefined : keys[after];
  if (!to) return from.value;
  const t = (frame - from.frame) / (to.frame - from.frame);
  return from.value + (to.value - from.value) * progress(from.interpolation, t);
}

export const animated = (param: Param) => (param.keyframes?.length ?? 0) > 0;

export const keyframeAt = (param: Param, frame: number) => param.keyframes?.find((k) => k.frame === frame);

/** ตำแหน่ง Keyframe บน Timeline ของทุกค่าในคลิปรวมทั้ง Effect ไม่ซ้ำ เรียงจากน้อยไปมาก เฉพาะที่อยู่ในคลิป */
export function keyframeFrames(clip: Clip, kinds: ParamKind[] = PARAM_KINDS): number[] {
  const t = transformOf(clip);
  const frames = new Set<number>();
  const params = [...kinds.map((kind) => t[kind]), ...(clip.effects ?? []).flatMap((e) => Object.values(e.params)), ...(clip.volume ? [clip.volume] : [])];
  for (const param of params) {
    for (const k of param.keyframes ?? []) {
      if (k.frame >= 0 && k.frame < clip.duration) frames.add(clip.start + k.frame);
    }
  }
  return [...frames].sort((a, b) => a - b);
}

/** ตำแหน่งที่ใช้แก้ค่าของคลิป: Playhead ถ้าอยู่บนคลิป ไม่อย่างนั้นคือขอบคลิปที่ใกล้ที่สุด */
export const frameInClip = (clip: Clip, frame: number) =>
  Math.min(clip.start + clip.duration - 1, Math.max(clip.start, frame));

export function roundFor(kind: ParamKind, value: number): number {
  const digits = kind === "x" || kind === "y" ? 0 : 1;
  const f = 10 ** digits;
  return Math.round(value * f) / f;
}
