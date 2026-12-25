import type { AudioInfo } from "../generated/AudioInfo";
import type { Clip } from "../generated/Clip";
import type { MediaRef } from "../generated/MediaRef";
import type { Project } from "../generated/Project";
import { fileName } from "../services/format";
import { allClips, linkedIds } from "./geometry";

/** แทร็กเสียงทุกแทร็กตามลำดับในไฟล์ */
export const soundsOf = (media: MediaRef): AudioInfo[] => (media.info.audio ? [media.info.audio, ...(media.info.moreAudio ?? [])] : []);

/** ชื่อแทร็กตามที่โปรแกรมอัดตั้งไว้ ถ้ามี */
export function soundName(media: MediaRef, sound: number): string {
  const title = soundsOf(media)[sound]?.title;
  return `เสียง ${sound + 1}${title ? ` · ${title}` : ""}`;
}

/** แทร็กเสียงของไฟล์ที่คลิปนี้และคลิปที่ลิงก์กันใช้อยู่ */
export function chosenSounds(project: Project, id: string): number[] {
  const group = new Set(linkedIds(project, id));
  return allClips(project, "audio").filter((c) => group.has(c.id)).map((c) => c.sound ?? 0).sort((a, b) => a - b);
}

/** มีเสียงที่แยกไว้ของไฟล์เดียวกับคลิปที่เลือก และมีคลิปภาพให้รวม */
export function canLink(project: Project, ids: ReadonlySet<string>): boolean {
  const files = new Set(allClips(project).filter((c) => ids.has(c.id) && !c.text).map((c) => c.mediaId));
  const has = (clips: Clip[]) => clips.some((c) => files.has(c.mediaId));
  return has(allClips(project, "audio").filter((c) => c.link === null)) && has(allClips(project, "visual"));
}

/** บอกเมื่อวางไฟล์แล้วเสียงมาไม่ครบ เพราะ track เสียงที่ว่างมีไม่พอ */
export function missingSoundsNotice(before: Project, after: Project): string | null {
  const old = new Set(allClips(before).map((c) => c.id));
  for (const clip of allClips(after)) {
    const media = after.media.find((m) => m.id === clip.mediaId);
    if (old.has(clip.id) || !media) continue;
    const [all, placed] = [soundsOf(media).length, chosenSounds(after, clip.id).length];
    if (placed < all) {
      return `${fileName(media.path)} มีเสียง ${all} แทร็ก วางไป ${placed} แทร็กตาม track ที่ว่าง คลิกขวาที่คลิปเพื่อเลือกเสียงเพิ่ม`;
    }
  }
  return null;
}
