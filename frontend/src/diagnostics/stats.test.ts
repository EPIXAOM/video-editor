import { expect, test } from "vitest";
import { parseFrame, readPatternIndex } from "../preview/frame";
import { summarize } from "./stats";

test("summary uses nearest-rank percentiles and leaves input unsorted", () => {
  const values = [5, 1, 4, 2, 3];
  expect(summarize(values)).toEqual({ median: 3, p95: 5, max: 5 });
  expect(values[0]).toBe(5);
});

test("frame header matches the Rust layout", () => {
  const buffer = new ArrayBuffer(18);
  const view = new DataView(buffer);
  view.setUint32(0, 1234, true);
  view.setFloat64(8, 99.5, true);
  view.setUint8(17, 7);
  const frame = parseFrame(buffer, 16);
  expect([frame.index, frame.sentAt, frame.yuv.length, frame.yuv[1]]).toEqual([1234, 99.5, 2, 7]);
});

test("pattern index reads bits from left to right", () => {
  const width = 960;
  const yuv = new Uint8Array(width * 16).fill(16);
  for (const bit of [0, 2, 10]) yuv.fill(235, 8 * width + bit * 16, 8 * width + bit * 16 + 16);
  expect(readPatternIndex(yuv, width)).toBe(1 + 4 + 1024);
});
