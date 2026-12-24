import { expect, test } from "vitest";
import { layoutFor, visibleRange } from "./window";

test("a large list draws only what is near the screen", () => {
  const layout = layoutFor("grid", 420);
  expect(layout.columns).toBe(3);
  const step = layout.row + layout.gap;
  const range = visibleRange(layout, 5000, step * 800, 600);
  expect(range.to - range.from).toBeLessThan(60);
  expect(range.from).toBe(797 * 3);
  // ความสูงรวมต้องเท่าเดิมไม่ว่าเลื่อนไปที่ใด
  const drawn = Math.ceil((range.to - range.from) / 3);
  expect(range.before + drawn * step + range.after).toBe(Math.ceil(5000 / 3) * step);
});

test("the end, a short list and an empty list", () => {
  const list = layoutFor("list", 420);
  expect(visibleRange(list, 5000, 1e9, 600).to).toBe(5000);
  expect(visibleRange(list, 5000, 1e9, 600).from).toBeLessThan(5000);
  expect(visibleRange(list, 4, 0, 600)).toEqual({ from: 0, to: 4, before: 0, after: 0 });
  expect(visibleRange(list, 0, 0, 600)).toEqual({ from: 0, to: 0, before: 0, after: 0 });
});
