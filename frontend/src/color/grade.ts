import type { Clip } from "../generated/Clip";
import type { Effect } from "../generated/Effect";
import type { Param } from "../generated/Param";
import type { ParamSpec } from "../generated/ParamSpec";
import type { Project } from "../generated/Project";
import type { TimelineCommand } from "../generated/TimelineCommand";
import { animated } from "../keyframes";
import { startGesture } from "../services/gesture";
import { clipUnder } from "../timeline/geometry";
import type { CurvePoint } from "./curve";

/** Rust ตีความเป็น Color ตัวแรกของคลิป และสร้างให้ถ้ายังไม่มี */
export const FIRST_GRADE = "00000000-0000-0000-0000-000000000000";

/** ทุกอย่างที่ช่องปรับสีต้องใช้ */
export interface GradeTarget {
  clip: Clip;
  /** id ที่ใช้ในคำสั่ง */
  effect: string;
  node: Effect | undefined;
  specs: Map<string, ParamSpec>;
  /** เฟรมบน Timeline ที่ค่ามีผล */
  at: number;
}

export const gradesOf = (clip: Clip): Effect[] => (clip.effects ?? []).filter((e) => e.kind === "grade");

/** คลิปภาพที่จะปรับสี: คลิปที่เลือก (ตัวที่อยู่ใต้ Playhead ก่อน) ถ้าไม่ได้เลือกคือคลิปใต้ Playhead */
export function clipToGrade(project: Project, chosen: ReadonlySet<string>, frame: number): Clip | undefined {
  const visual = { ...project, tracks: project.tracks.filter((t) => t.kind === "visual") };
  const picked = visual.tracks.flatMap((t) => t.clips).filter((c) => chosen.has(c.id));
  const under = clipUnder(visual, frame, chosen);
  if (picked.length === 0) return under;
  return picked.find((c) => c.id === under?.id) ?? picked[0];
}

export const paramOf = (t: GradeTarget, key: string): Param =>
  t.node?.params[key] ?? { value: t.specs.get(key)?.default ?? 0 };

export const curveOf = (t: GradeTarget, name: string): CurvePoint[] | undefined => t.node?.curves?.[name];

export function isChanged(t: GradeTarget, key: string): boolean {
  const param = paramOf(t, key);
  return animated(param) || param.value !== t.specs.get(key)?.default;
}

export const setParam = (t: GradeTarget, key: string, value: number): TimelineCommand => ({
  type: "setEffectParam", clip: t.clip.id, effect: t.effect, key, value, frame: t.at,
});

export const setCurve = (t: GradeTarget, curve: string, points: CurvePoint[]): TimelineCommand => ({
  type: "setEffectCurve", clip: t.clip.id, effect: t.effect, curve, points,
});

/** คืนค่าเริ่มต้นหลายค่าในขั้นเดียวของ Undo */
export function resetAll(t: GradeTarget, keys: string[], curves: string[] = []) {
  const commands: TimelineCommand[] = [
    ...keys.filter((key) => isChanged(t, key)).map((key): TimelineCommand => ({ type: "resetEffect", clip: t.clip.id, effect: t.effect, key })),
    ...curves.filter((name) => curveOf(t, name)).map((name) => setCurve(t, name, [])),
  ];
  if (commands.length > 0) startGesture().send(...commands);
}
