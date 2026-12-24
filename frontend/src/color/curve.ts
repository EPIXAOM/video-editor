// เส้นโค้งแบบเดียวกับ crates/core/src/color.rs ใช้วาดเส้นบนจอ ส่วนภาพจริงคิดใน Rust

export type CurvePoint = [number, number];

export const MAX_POINTS = 16;
/** ระยะห่างน้อยที่สุดของจุดข้างกัน */
const GAP = 0.01;

/** ปลายสองข้างของเส้นตามสีต่อกัน (periodic) */
export function curveAt(source: CurvePoint[], periodic: boolean): (x: number) => number {
  const points = periodic
    ? [-1, 0, 1].flatMap((by) => source.map(([x, y]): CurvePoint => [x + by, y]))
    : source;
  const first = points[0];
  const last = points.at(-1);
  if (!first || !last) return (x) => x;
  const at = (i: number) => points[i] as CurvePoint;
  const secant = (i: number) => (at(i + 1)[1] - at(i)[1]) / (at(i + 1)[0] - at(i)[0]);
  const end = points.length - 1;
  const slopes = points.map((_, i) => {
    if (end === 0) return 0;
    if (i === 0) return secant(0);
    if (i === end) return secant(end - 1);
    const before = secant(i - 1);
    const after = secant(i);
    if (before * after <= 0) return 0;
    const h0 = at(i)[0] - at(i - 1)[0];
    const h1 = at(i + 1)[0] - at(i)[0];
    const w0 = 2 * h1 + h0;
    const w1 = h1 + 2 * h0;
    return (w0 + w1) / (w0 / before + w1 / after);
  });
  return (x) => {
    if (x <= first[0]) return first[1];
    if (x >= last[0]) return last[1];
    const i = points.findIndex((p) => p[0] > x) - 1;
    const [ax, ay] = at(i);
    const [bx, by] = at(i + 1);
    const h = bx - ax;
    const t = (x - ax) / h;
    const y =
      (2 * t ** 3 - 3 * t ** 2 + 1) * ay +
      (t ** 3 - 2 * t ** 2 + t) * h * (slopes[i] as number) +
      (3 * t ** 2 - 2 * t ** 3) * by +
      (t ** 3 - t ** 2) * h * (slopes[i + 1] as number);
    return Math.min(1, Math.max(0, y));
  };
}

const clamp = (v: number, low: number, high: number) => Math.min(high, Math.max(low, v));
const tidy = (v: number) => Math.round(v * 1e4) / 1e4;

/** ย้ายจุดโดยไม่ข้ามจุดข้างเคียงและไม่ออกนอกกรอบ */
export function movePoint(points: CurvePoint[], index: number, [x, y]: CurvePoint, periodic: boolean): CurvePoint[] {
  const low = index > 0 ? (points[index - 1] as CurvePoint)[0] + GAP : 0;
  // 0 กับ 1 เป็นสีเดียวกันบนเส้นตามสี
  const high = index < points.length - 1 ? (points[index + 1] as CurvePoint)[0] - GAP : periodic ? 1 - GAP : 1;
  const moved: CurvePoint = [tidy(clamp(x, Math.min(low, high), high)), tidy(clamp(y, 0, 1))];
  return points.map((p, i) => (i === index ? moved : p));
}

/** เพิ่มจุดที่ x คืน null ถ้าเต็มหรือชิดจุดเดิมเกินไป */
export function addPoint(points: CurvePoint[], [x, y]: CurvePoint, periodic: boolean): { points: CurvePoint[]; index: number } | null {
  const at = tidy(clamp(x, 0, periodic ? 1 - GAP : 1));
  if (points.length >= MAX_POINTS || points.some((p) => Math.abs(p[0] - at) < GAP)) return null;
  const index = points.filter((p) => p[0] < at).length;
  return { points: points.toSpliced(index, 0, [at, tidy(clamp(y, 0, 1))]), index };
}

export const removePoint = (points: CurvePoint[], index: number, periodic: boolean): CurvePoint[] =>
  points.length > (periodic ? 1 : 2) ? points.filter((_, i) => i !== index) : points;
