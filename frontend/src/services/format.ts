import type { FrameRate } from "../generated/FrameRate";

export const TICKS_PER_SECOND = 705_600_000;

export function formatDuration(ticks: number, decimals = 0): string {
  const total = Number((ticks / TICKS_PER_SECOND).toFixed(decimals));
  const pad = (n: number) => String(n).padStart(2, "0");
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const width = decimals > 0 ? decimals + 3 : 2;
  const tail = (total % 60).toFixed(decimals).padStart(width, "0");
  return hours > 0 ? `${hours}:${pad(minutes)}:${tail}` : `${minutes}:${tail}`;
}

export function formatFrameRate({ num, den }: FrameRate): string {
  return String(Number((num / den).toFixed(3)));
}

export function formatSize(bytes: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1000 && unit < units.length - 1) {
    value /= 1000;
    unit++;
  }
  return `${unit === 0 ? value : value.toFixed(1)} ${units[unit]}`;
}

export function fileName(path: string): string {
  return path.slice(Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/")) + 1);
}

const dateTime = new Intl.DateTimeFormat("th-TH", { dateStyle: "medium", timeStyle: "short" });
export const formatDate = (ms: number) => dateTime.format(ms);
const exact = new Intl.DateTimeFormat("th-TH", { dateStyle: "medium", timeStyle: "medium" });
export const formatDateExact = (ms: number) => exact.format(ms);
