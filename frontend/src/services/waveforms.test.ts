import { expect, test } from "vitest";
import { peakColumns } from "./waveforms";

test("each pixel shows the loudest moment it covers", () => {
  // ดังเฉพาะช่วงวินาทีที่ 1
  const peaks = new Uint8Array(300).fill(255, 100, 200);
  expect([...peakColumns(peaks, 0, 0.5, 6)]).toEqual([0, 0, 1, 1, 0, 0]);
  expect([...peakColumns(peaks, 0.75, 0.25, 3)]).toEqual([0, 1, 1]);
  // ขยายจนหนึ่งค่ากินหลายพิกเซล และเลยท้ายไฟล์
  expect([...peakColumns(peaks, 0.99, 0.005, 4)]).toEqual([0, 0, 1, 1]);
  expect([...peakColumns(peaks, 2.9, 1, 2)]).toEqual([0, 0]);
});
