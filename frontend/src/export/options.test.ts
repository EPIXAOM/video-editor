import { expect, test } from "vitest";
import type { EncoderStatus } from "../generated/EncoderStatus";
import { defaultEncoder, exportSizes, formatRemaining } from "./options";

const project = (width: number, height: number) => ({
  width, height, frameRate: { num: 30, den: 1 }, sampleRate: 48000,
});

test("sizes keep the shape, stay even and never grow", () => {
  expect(exportSizes(project(1920, 1080))).toEqual([
    { width: 1920, height: 1080 }, { width: 1280, height: 720 }, { width: 854, height: 480 },
  ]);
  expect(exportSizes(project(1080, 1920))[1]).toEqual({ width: 720, height: 1280 });
  expect(exportSizes(project(320, 240))).toEqual([{ width: 320, height: 240 }]);
});

test("the first usable encoder of the codec is chosen", () => {
  const encoder = (name: string, codec: "H.264" | "H.265", usable: boolean): EncoderStatus => ({
    name, codec, usable, backend: "software", detail: null,
  });
  const all = [encoder("a", "H.264", false), encoder("b", "H.265", true), encoder("c", "H.264", true)];
  expect(defaultEncoder(all, "H.264")).toBe("c");
  expect(defaultEncoder(all.slice(0, 2), "H.264")).toBeNull();
});

test("remaining time is easy to read", () => {
  expect(formatRemaining(0)).toBe("ใกล้เสร็จแล้ว");
  expect(formatRemaining(12.2)).toBe("อีกประมาณ 13 วินาที");
  expect(formatRemaining(150)).toBe("อีกประมาณ 3 นาที");
  expect(formatRemaining(3900)).toBe("อีกประมาณ 1 ชม. 5 นาที");
});
