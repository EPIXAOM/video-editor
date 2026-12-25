import type { Clip } from "../generated/Clip";
import type { FrameRate } from "../generated/FrameRate";
import type { Marker } from "../generated/Marker";
import type { Project } from "../generated/Project";
import type { PasteItem } from "../generated/PasteItem";
import type { Track } from "../generated/Track";
import type { TrackKind } from "../generated/TrackKind";
import { fileName } from "../services/format";

export const MIN_SCALE = 0.002;
export const MAX_SCALE = 24;

/** ชื่อไฟล์ หรือบรรทัดแรกของข้อความ */
export function clipName(project: Project, clip: Clip): string {
  if (clip.text) return clip.text.content.split("\n").find((line) => line.trim())?.trim() ?? "(ข้อความว่าง)";
  const media = project.media.find((m) => m.id === clip.mediaId);
  return media ? fileName(media.path) : "";
}

export const clipEnd = (clip: Clip) => clip.start + clip.duration;
export const allClips = (project: Project, kind?: TrackKind) =>
  project.tracks.filter((t) => !kind || t.kind === kind).flatMap((t) => t.clips);
const nominal = ({ num, den }: FrameRate) => Math.round(num / den);
const pad = (n: number) => String(n).padStart(2, "0");

/** ชั่วโมง:นาที:วินาที:เฟรม แบบ non-drop */
export function formatTimecode(frame: number, rate: FrameRate): string {
  const fps = nominal(rate);
  const seconds = Math.floor(frame / fps);
  const parts = [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60, frame % fps];
  return parts.map(pad).join(":");
}

/** รับเวลาที่เว้นหน่วยใหญ่ไว้ เช่น 5:12 คือ 5 วินาที 12 เฟรม null คืออ่านไม่ได้ */
export function parseTimecode(text: string, rate: FrameRate): number | null {
  const parts = text.trim().split(/[:.;]/);
  if (parts.length > 4 || parts.some((p) => !/^\d{1,5}$/.test(p.trim()))) return null;
  const [frames = 0, seconds = 0, minutes = 0, hours = 0] = parts.map(Number).reverse();
  return ((hours * 60 + minutes) * 60 + seconds) * nominal(rate) + frames;
}

/** Marker ที่ไม่ได้ตั้งชื่อเรียกตามลำดับเวลา */
export function markerName(marker: Marker, all: Marker[]): string {
  if (marker.name) return marker.name;
  const place = all.findIndex((m) => m.id === marker.id);
  return `${marker.length > 0 ? "ช่วง" : "Marker"} ${place + 1}`;
}

/** ระยะห่างของขีดบนไม้บรรทัดเป็นเฟรม ให้ตัวเลขไม่ชนกัน */
export function rulerStep(scale: number, rate: FrameRate): number {
  const fps = nominal(rate);
  const frames = [1, 2, 5, 10].filter((n) => n < fps);
  const seconds = [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800, 3600, 7200].map((s) => s * fps);
  const steps = [...frames, ...seconds];
  return steps.find((step) => step * scale >= 96) ?? 7200 * fps;
}

/** คลิปนี้และคลิปที่ลิงก์กัน */
export function linkedIds(project: Project, id: string): string[] {
  const clips = allClips(project);
  const link = clips.find((c) => c.id === id)?.link;
  return clips.filter((c) => c.id === id || (link != null && c.link === link)).map((c) => c.id);
}

/** ขอบคลิปอื่น Marker จุดเริ่ม และ Playhead */
export function snapPoints(project: Project, ignore: ReadonlySet<string>, playhead: number): number[] {
  const others = allClips(project).filter((c) => !ignore.has(c.id));
  const marks = (project.markers ?? []).flatMap((m) => [m.start, m.start + m.length]);
  return [0, playhead, ...marks, ...others.flatMap((c) => [c.start, clipEnd(c)])];
}

/** ขยับ `frame` ให้ขอบใดขอบหนึ่งตรงกับจุดที่ใกล้สุดในระยะ คืนตำแหน่งใหม่และจุดที่ดูดติด */
export function snap(
  frame: number, edges: number[], points: number[], tolerance: number,
): { frame: number; at: number | null } {
  let best = { frame, at: null as number | null, distance: tolerance };
  for (const edge of edges) {
    for (const point of points) {
      const distance = Math.abs(frame + edge - point);
      if (distance < best.distance || (distance === best.distance && best.at === null)) {
        best = { frame: point - edge, at: point, distance };
      }
    }
  }
  return { frame: best.frame, at: best.at };
}

const middle = (clip: Clip) => clip.start + Math.floor(clip.duration / 2);

/** จุดที่คลิปจะถูกแทรกเมื่อปล่อยทับคลิปอื่น null ถ้าปลายทางว่าง ต้องตรงกับ `move_clip` ใน edit.rs */
export function moveMarker(project: Project, id: string, to: number): number | null {
  const group = new Set(linkedIds(project, id));
  const clip = allClips(project).find((c) => c.id === id);
  if (!clip) return null;
  const tracks = project.tracks.filter((t) => t.clips.some((c) => group.has(c.id)));
  const others = tracks.flatMap((t) => t.clips).filter((c) => !group.has(c.id));
  const end = to + clip.duration;
  if (!others.some((c) => c.start < end && to < clipEnd(c))) return null;
  if (to > clip.start) {
    const passed = others.filter((c) => middle(c) < end).map(clipEnd);
    return Math.max(clipEnd(clip), ...passed);
  }
  const ahead = others.filter((c) => middle(c) > to).map((c) => c.start);
  return Math.min(clip.start, ...ahead);
}

/** จุดที่ไฟล์จะถูกวาง ต้องตรงกับ `drop_group` ใน edit.rs */
export function placeMarker(tracks: Track[], at: number): number {
  const under = tracks.flatMap((t) => t.clips).find((c) => c.start <= at && at < clipEnd(c));
  if (!under) return at;
  return at < middle(under) ? under.start : clipEnd(under);
}

/** คลิปที่เลือกพร้อมคลิปที่ลิงก์กัน ตำแหน่งนับจากคลิปแรกสุดของชุด */
export function copyItems(project: Project, ids: ReadonlySet<string>): PasteItem[] {
  const wanted = new Set([...ids].flatMap((id) => linkedIds(project, id)));
  const chosen = project.tracks.flatMap((t) => t.clips.filter((c) => wanted.has(c.id)).map((c) => ({ track: t.id, c })));
  const first = Math.min(...chosen.map(({ c }) => c.start));
  return chosen.map(({ track, c }) => ({
    track, media: c.mediaId, offset: c.start - first, duration: c.duration, sourceIn: c.sourceIn, speed: c.speed, link: c.link,
    ...(c.sound ? { sound: c.sound } : {}),
    ...(c.text ? { text: c.text } : {}),
    ...(c.transform ? { transform: c.transform } : {}),
    ...(c.effects ? { effects: c.effects } : {}),
    ...(c.transitions ? { transitions: c.transitions } : {}),
    ...(c.volume ? { volume: c.volume } : {}),
  }));
}

/** ความยาวของชุดคลิปที่คัดลอก */
export const itemsSpan = (items: PasteItem[]) => Math.max(0, ...items.map((i) => i.offset + i.duration));

/** คลิปที่คำสั่ง Ripple Trim ด้วยคีย์ใช้: คลิปที่เลือกใต้ Playhead ก่อน แล้วจึงคลิปภาพบนสุด */
export function clipUnder(project: Project, frame: number, chosen: ReadonlySet<string>): Clip | undefined {
  const under = (t: Track) => t.clips.find((c) => c.start <= frame && frame < clipEnd(c));
  const visual = project.tracks.filter((t) => t.kind === "visual" && !t.locked && !t.hidden).reverse();
  const audio = project.tracks.filter((t) => t.kind === "audio" && !t.locked);
  const all = [...visual, ...audio].map(under).filter((c): c is Clip => c !== undefined);
  return all.find((c) => chosen.has(c.id)) ?? all[0];
}
