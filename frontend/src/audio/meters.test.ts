import { describe, expect, it } from "vitest";
import { FLOOR, decibels, fall, fraction, push, silent } from "./meters";

describe("มาตรวัดเสียง", () => {
  it("แปลงยอดคลื่นเป็น dB และความสูง", () => {
    expect(decibels(1)).toBe(0);
    expect(decibels(0.5)).toBeCloseTo(-6.02, 2);
    expect(decibels(0)).toBe(FLOOR);
    expect([fraction(-90), fraction(-60), fraction(6), fraction(20)]).toEqual([0, 0, 1, 1]);
  });

  it("ขึ้นทันที ลงทีละน้อย และค้างยอดไว้", () => {
    const m = silent();
    push(m, [1, 0.1], 0);
    expect(m.level[0]).toBe(0);
    expect(m.level[1]).toBeCloseTo(-20, 5);
    expect(fall(m, 0.5, 500)).toBe(true);
    push(m, [0.001, 0], 500);
    expect(m.level[0]).toBe(-13);
    expect(m.held[0]).toBe(0);
    expect(m.peak).toBe(0);
    for (let t = 600; t < 6000; t += 100) fall(m, 0.1, t);
    expect(m.held).toEqual([FLOOR, FLOOR]);
    expect(fall(m, 0.1, 6000)).toBe(false);
    expect(m.peak).toBe(0);
  });
});
