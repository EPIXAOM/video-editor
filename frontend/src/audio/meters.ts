// มาตรวัดเสียงไม่ผ่าน React เพราะมา 30 ครั้งต่อวินาทีต่อทุก track

/** ช่องของ Master ในมาตรวัดและใน Mixer */
export const MASTER = "master";
export const FLOOR = -60;
export const TOP = 6;
/** ลดลงกี่ dB ต่อวินาทีเมื่อเสียงเบาลง ใกล้เคียงมาตรวัดทั่วไป */
const FALL = 26;
/** ขีดยอดค้างไว้กี่มิลลิวินาที */
const HOLD = 1200;

export interface Meter {
  /** ระดับที่แสดงของซ้ายและขวาเป็น dB */
  level: [number, number];
  /** ขีดยอดที่ค้างไว้ */
  held: [number, number];
  heldAt: [number, number];
  /** ยอดสูงสุดตั้งแต่เริ่มเล่น */
  peak: number;
}

export const decibels = (peak: number) => (peak > 0 ? Math.max(FLOOR, 20 * Math.log10(peak)) : FLOOR);
/** ความสูงของแถบ 0 ถึง 1 */
export const fraction = (db: number) => Math.min(1, Math.max(0, (db - FLOOR) / (TOP - FLOOR)));

export const silent = (): Meter => ({ level: [FLOOR, FLOOR], held: [FLOOR, FLOOR], heldAt: [0, 0], peak: -Infinity });

/** รับยอดคลื่นใหม่ ระดับขึ้นทันทีแต่ลงทีละน้อย */
export function push(meter: Meter, peaks: readonly number[], now: number) {
  for (const side of [0, 1] as const) {
    const db = decibels(peaks[side] ?? 0);
    meter.level[side] = Math.max(meter.level[side], db);
    if (db >= meter.held[side]) {
      meter.held[side] = db;
      meter.heldAt[side] = now;
    }
    if (db > FLOOR) meter.peak = Math.max(meter.peak, db);
  }
}

/** คืน true ถ้ายังมีอะไรเคลื่อนไหวอยู่ */
export function fall(meter: Meter, seconds: number, now: number): boolean {
  let moving = false;
  for (const side of [0, 1] as const) {
    meter.level[side] = Math.max(FLOOR, meter.level[side] - FALL * seconds);
    if (now - meter.heldAt[side] > HOLD) meter.held[side] = Math.max(meter.level[side], meter.held[side] - FALL * seconds);
    moving ||= meter.held[side] > FLOOR || meter.level[side] > FLOOR;
  }
  return moving;
}

const meters = new Map<string, Meter>();
const views = new Set<{ id: string; draw: (meter: Meter) => void }>();
let running = 0;
let last = 0;

export function meterOf(id: string): Meter {
  let meter = meters.get(id);
  if (!meter) meters.set(id, (meter = silent()));
  return meter;
}

const drawAll = () => views.forEach((v) => v.draw(meterOf(v.id)));

function tick(now: number) {
  const seconds = Math.min(0.1, (now - last) / 1000);
  last = now;
  let moving = false;
  for (const meter of meters.values()) moving = fall(meter, seconds, now) || moving;
  drawAll();
  running = moving ? requestAnimationFrame(tick) : 0;
}

export function receiveLevels(ids: string[], tracks: number[][], master: number[]) {
  const now = performance.now();
  ids.forEach((id, i) => push(meterOf(id), tracks[i] ?? [], now));
  push(meterOf(MASTER), master, now);
  if (!running) {
    last = now;
    running = requestAnimationFrame(tick);
  }
}

export function clearPeak(id: string) {
  meterOf(id).peak = -Infinity;
  drawAll();
}

/** เริ่มเล่นใหม่ ยอดสูงสุดนับใหม่ */
export function clearPeaks() {
  meters.forEach((m) => (m.peak = -Infinity));
  drawAll();
}

export function showMeter(id: string, draw: (meter: Meter) => void): () => void {
  const view = { id, draw };
  views.add(view);
  draw(meterOf(id));
  return () => {
    views.delete(view);
  };
}
