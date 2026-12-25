import { expect, test } from "vitest";
import type { Param } from "../generated/Param";
import { clampMove, graphOf, keysIn, motionLabels } from "./lanes";

const linear = { type: "linear" } as const;
const param: Param = {
  value: 0,
  keyframes: [{ frame: -5, value: 0, interpolation: linear }, { frame: 10, value: 100, interpolation: { type: "hold" } }, { frame: 20, value: 0, interpolation: linear }],
};

test("moved keyframes stay inside the clip", () => {
  expect(clampMove([5, 20], -10, 60)).toBe(-5);
  expect(clampMove([5, 20], 100, 60)).toBe(39);
  expect(clampMove([5, 20], 3, 60)).toBe(3);
  expect(clampMove([], 3, 60)).toBe(0);
});

test("the graph passes through every keyframe and keeps jumps sharp", () => {
  const { points, low, high } = graphOf(param, 5000);
  expect(points.length).toBeLessThan(400);
  const at = (frame: number) => points.find((p) => p.frame === frame)?.value;
  expect([at(10), at(19), at(20), at(4999)]).toEqual([100, 100, 0, 0]);
  expect(low).toBeLessThan(0);
  expect(high).toBeGreaterThan(100);
  const flat = graphOf({ value: 0 }, 1);
  expect(flat.points).toEqual([{ frame: 0, value: 0 }]);
  expect(flat.high).toBeGreaterThan(flat.low);
});

test("keyframes cut off by a trim are not shown", () => {
  expect(keysIn(param, 20).map((k) => k.frame)).toEqual([10]);
});

test("a motion is described by what it moves", () => {
  expect(motionLabels({ params: { y: param, cropLeft: param } })).toEqual(["ตำแหน่ง", "ตัดขอบ"]);
  expect(motionLabels(undefined)).toEqual([]);
});
