import { describe, expect, it } from "vitest";
import type { Clip } from "./generated/Clip";
import type { Interpolation } from "./generated/Interpolation";
import type { Param } from "./generated/Param";
import { keyframeFrames, paramAt, progress } from "./keyframes";

const keyed = (interpolation: Interpolation): Param => ({
  value: 0,
  keyframes: [
    { frame: 10, value: 0, interpolation },
    { frame: 20, value: 100, interpolation: { type: "linear" } },
  ],
});

const all: Interpolation[] = [
  { type: "linear" }, { type: "easeIn" }, { type: "easeOut" }, { type: "easeInOut" },
  { type: "bezier", x1: 0.2, y1: 0.8, x2: 0.3, y2: 1 }, { type: "hold" },
];

describe("keyframes", () => {
  it("start and end on their keyframes, and hold outside", () => {
    for (const i of all) {
      const p = keyed(i);
      expect(paramAt(p, 10)).toBeCloseTo(0);
      expect(paramAt(p, 20)).toBeCloseTo(100);
      expect(paramAt(p, 0)).toBeCloseTo(0);
      expect(paramAt(p, 30)).toBeCloseTo(100);
    }
  });

  it("follow each curve in the middle, like the Rust version", () => {
    const middle = (i: Interpolation) => paramAt(keyed(i), 15);
    expect(middle({ type: "linear" })).toBeCloseTo(50);
    const easeIn = middle({ type: "easeIn" });
    expect(easeIn).toBeGreaterThan(25);
    expect(easeIn).toBeLessThan(40);
    expect(easeIn + middle({ type: "easeOut" })).toBeCloseTo(100);
    expect(middle({ type: "easeInOut" })).toBeCloseTo(50);
    expect(middle({ type: "hold" })).toBe(0);
    expect(progress({ type: "easeIn" }, 0.25)).toBeCloseTo(0.0935, 3);
    expect(progress({ type: "easeInOut" }, 0.25)).toBeCloseTo(0.1291, 3);
  });

  it("without keyframes the value holds", () => {
    expect(paramAt({ value: 42 }, 1000)).toBe(42);
  });

  it("lists keyframes inside the clip on the timeline", () => {
    const clip = {
      id: "c", mediaId: "m", start: 100, duration: 15, sourceIn: 0, speed: 100, link: null,
      transform: { ...emptyTransform(), opacity: keyed({ type: "linear" }), x: { value: 0, keyframes: [{ frame: -5, value: 0, interpolation: { type: "linear" } }, { frame: 10, value: 1, interpolation: { type: "linear" } }] } },
    } as unknown as Clip;
    expect(keyframeFrames(clip)).toEqual([110]);
  });

  it("lists effect keyframes too", () => {
    const clip = {
      id: "c", mediaId: "m", start: 100, duration: 15, sourceIn: 0, speed: 100, link: null,
      effects: [{ id: "e", kind: "blur", enabled: true, params: { radius: { value: 0, keyframes: [{ frame: 3, value: 0, interpolation: { type: "linear" } }, { frame: 20, value: 9, interpolation: { type: "linear" } }] } } }],
    } as unknown as Clip;
    expect(keyframeFrames(clip)).toEqual([103]);
  });
});

function emptyTransform() {
  const p = (value: number): Param => ({ value });
  return { x: p(0), y: p(0), scale: p(100), rotation: p(0), opacity: p(100), cropLeft: p(0), cropTop: p(0), cropRight: p(0), cropBottom: p(0) };
}
