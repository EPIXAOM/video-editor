import { expect, test } from "vitest";
import type { ExportField } from "../generated/ExportField";
import { formatBitrate, formatRemaining, optionKey, valueOf } from "./options";

test("a choice survives the trip through a select box", () => {
  const values = [null, 720, true, "H.265", { num: 24000, den: 1001 }];
  const field: ExportField = {
    key: "x", label: "x", selected: 0, blocked: null,
    choices: values.map((value) => ({ value, label: "", blocked: null })),
  };
  for (const value of values) expect(valueOf(field, optionKey(value))).toEqual(value);
  expect(new Set(values.map(optionKey)).size).toBe(values.length);
});

test("bitrates are short", () => {
  expect(formatBitrate(9_953_280)).toBe("10.0 Mbps");
  expect(formatBitrate(39_813_120)).toBe("40 Mbps");
});

test("remaining time is easy to read", () => {
  expect(formatRemaining(0)).toBe("ใกล้เสร็จแล้ว");
  expect(formatRemaining(12.2)).toBe("อีกประมาณ 13 วินาที");
  expect(formatRemaining(150)).toBe("อีกประมาณ 3 นาที");
  expect(formatRemaining(3900)).toBe("อีกประมาณ 1 ชม. 5 นาที");
});
