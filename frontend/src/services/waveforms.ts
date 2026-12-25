import { useEffect, useState } from "react";
import type { MediaRef } from "../generated/MediaRef";
import { api } from "./api";

/** ต้องตรงกับ `PEAKS_PER_SECOND` ใน crates/media/src/waveform.rs */
export const PEAKS_PER_SECOND = 100;

const cache = new Map<string, Promise<Uint8Array>>();

function load(media: MediaRef, sound: number): Promise<Uint8Array> {
  const key = `${media.fingerprint}-${sound}`;
  let peaks = cache.get(key);
  if (!peaks) {
    peaks = api.waveform(media.id, sound).then((bytes) => new Uint8Array(bytes));
    cache.set(key, peaks);
    // ให้ลองใหม่ได้เมื่อไฟล์กลับมา
    peaks.catch(() => cache.delete(key));
  }
  return peaks;
}

export const clearWaveforms = () => cache.clear();

/** null ระหว่างรอ หรือเมื่ออ่านเสียงไม่ได้ */
export function useWaveform(media: MediaRef, sound: number): Uint8Array | null {
  const [peaks, setPeaks] = useState<Uint8Array | null>(null);
  useEffect(() => {
    let active = true;
    load(media, sound).then((p) => active && setPeaks(p), () => {});
    return () => {
      active = false;
    };
  }, [media, sound]);
  return peaks;
}

/** ค่าสูงสุดของแต่ละพิกเซล 0 ถึง 1 เวลาเป็นวินาทีในไฟล์ต้นฉบับ */
export function peakColumns(peaks: Uint8Array, from: number, secondsPerPixel: number, width: number): Float32Array {
  const columns = new Float32Array(width);
  const step = secondsPerPixel * PEAKS_PER_SECOND;
  const first = from * PEAKS_PER_SECOND;
  for (let x = 0; x < width; x++) {
    const start = Math.floor(first + x * step);
    const end = Math.max(start + 1, Math.floor(first + (x + 1) * step));
    let peak = 0;
    for (let i = Math.max(0, start); i < end && i < peaks.length; i++) peak = Math.max(peak, peaks[i] ?? 0);
    columns[x] = peak / 255;
  }
  return columns;
}
