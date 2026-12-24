import { describe, expect, it } from "vitest";
import { type CurvePoint, MAX_POINTS, addPoint, curveAt, movePoint, removePoint } from "./curve";

const round = (v: number) => Math.round(v * 1e4) / 1e4;
const line: CurvePoint[] = [[0, 0], [1, 1]];

describe("curve", () => {
  it("matches the reference values in crates/core/src/color.rs", () => {
    const curve = curveAt([[0, 0], [0.25, 0.4], [1, 1]], false);
    expect([0.1, 0.25, 0.6, 0.9].map((x) => round(curve(x)))).toEqual([0.1713, 0.4, 0.7128, 0.9238]);
    const hue = curveAt([[0.1, 0.9], [0.6, 0.3]], true);
    expect([0, 0.35, 0.85, 0.99].map((x) => round(hue(x)))).toEqual([0.8376, 0.6, 0.6, 0.8257]);
  });

  it("keeps points in order and inside the box while dragging", () => {
    const three: CurvePoint[] = [[0, 0], [0.5, 0.5], [1, 1]];
    expect(movePoint(three, 1, [2, 3], false)[1]).toEqual([0.99, 1]);
    expect(movePoint(three, 1, [-1, -1], false)[1]).toEqual([0.01, 0]);
    expect(movePoint([[0.2, 0.5]], 0, [1, 0.7], true)[0]).toEqual([0.99, 0.7]);
  });

  it("adds points in order, refuses crowded or full curves, and keeps the minimum", () => {
    expect(addPoint(line, [0.4, 0.6], false)).toEqual({ points: [[0, 0], [0.4, 0.6], [1, 1]], index: 1 });
    expect(addPoint(line, [0.005, 0.6], false)).toBeNull();
    const full = Array.from({ length: MAX_POINTS }, (_, i): CurvePoint => [i / 20, 0.5]);
    expect(addPoint(full, [0.99, 0.5], false)).toBeNull();
    expect(removePoint(line, 0, false)).toBe(line);
    expect(removePoint([[0.1, 0.5], [0.2, 0.5]], 0, true)).toEqual([[0.2, 0.5]]);
  });
});
