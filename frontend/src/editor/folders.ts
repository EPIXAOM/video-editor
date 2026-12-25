import type { Folder } from "../generated/Folder";
import type { MediaRef } from "../generated/MediaRef";

const collator = new Intl.Collator("th", { numeric: true, sensitivity: "base" });

/** โฟลเดอร์และไฟล์ที่อยู่ข้างใน จัดไว้ให้ค้นได้เร็ว null คือชั้นนอกสุด */
export interface Tree {
  byId: ReadonlyMap<string, Folder>;
  inside: ReadonlyMap<string | null, Folder[]>;
  /** โฟลเดอร์ของไฟล์ ไฟล์ที่ไม่มีในนี้อยู่ชั้นนอกสุด */
  home: ReadonlyMap<string, string>;
}

export function treeOf(folders: readonly Folder[]): Tree {
  const inside = new Map<string | null, Folder[]>();
  const home = new Map<string, string>();
  for (const folder of [...folders].sort((a, b) => collator.compare(a.name, b.name))) {
    const beside = inside.get(folder.parent);
    if (beside) beside.push(folder);
    else inside.set(folder.parent, [folder]);
    for (const media of folder.media) home.set(media, folder.id);
  }
  return { byId: new Map(folders.map((f) => [f.id, f])), inside, home };
}

/** จากชั้นนอกสุดถึงโฟลเดอร์นี้ */
export function pathTo(tree: Tree, id: string | null): Folder[] {
  const path: Folder[] = [];
  for (let at = id && tree.byId.get(id); at; at = at.parent && tree.byId.get(at.parent)) path.unshift(at);
  return path;
}

/** ทุกโฟลเดอร์ข้างใน ไม่รวมตัวเอง */
export function innerFolders(tree: Tree, id: string | null): Folder[] {
  const found: Folder[] = [];
  const waiting = [...(tree.inside.get(id) ?? [])].reverse();
  for (let next = waiting.pop(); next; next = waiting.pop()) {
    found.push(next);
    waiting.push(...[...(tree.inside.get(next.id) ?? [])].reverse());
  }
  return found;
}

/** จำนวนไฟล์รวมทุกชั้นข้างใน */
export const filesIn = (tree: Tree, id: string): number =>
  innerFolders(tree, id).reduce((sum, f) => sum + f.media.length, tree.byId.get(id)?.media.length ?? 0);

/**
 * สิ่งที่แสดงเมื่อเปิดโฟลเดอร์ ก่อนเรียงลำดับ
 * `deep` ใช้ตอนค้นหาหรือกรอง ซึ่งต้องพบไฟล์ในโฟลเดอร์ย่อยด้วย
 */
export function contents(tree: Tree, media: MediaRef[], open: string | null, deep: boolean) {
  if (!deep) {
    return { folders: tree.inside.get(open) ?? [], media: media.filter((m) => (tree.home.get(m.id) ?? null) === open) };
  }
  const folders = innerFolders(tree, open);
  if (open === null) return { folders, media };
  const within = new Set([open, ...folders.map((f) => f.id)]);
  return { folders, media: media.filter((m) => within.has(tree.home.get(m.id) ?? "")) };
}

/** ที่ที่ย้ายไปได้: ไม่ใช่ที่เดิม และไม่ใช่ตัวเองหรือข้างในของโฟลเดอร์ที่กำลังย้าย */
export function destinations(tree: Tree, moving: ReadonlySet<string>, open: string | null): Folder[] {
  const blocked = new Set([...moving].flatMap((id) => [id, ...innerFolders(tree, id).map((f) => f.id)]));
  return innerFolders(tree, null).filter((f) => f.id !== open && !blocked.has(f.id));
}

/** โฟลเดอร์จริงใน Smart Bin จากตำแหน่งของไฟล์ id คือตำแหน่งของโฟลเดอร์ โฟลเดอร์ที่ไม่มีไฟล์สื่อจึงไม่แสดง */
export function binFoldersOf(files: readonly MediaRef[], root: string): Folder[] {
  const top = root.replace(/\\+$/, "");
  const found = new Map<string, Folder>();
  for (const { id, path } of files) {
    let at = top;
    const above: Folder[] = [];
    for (const name of path.slice(top.length + 1).split("\\").slice(0, -1)) {
      at = `${at}\\${name}`;
      const key = at.toLowerCase();
      let folder = found.get(key);
      if (!folder) {
        folder = { id: key, name, parent: above.at(-1)?.id ?? null, media: [] };
        found.set(key, folder);
      }
      above.push(folder);
    }
    above.at(-1)?.media.push(id);
  }
  return [...found.values()];
}

/** โฟลเดอร์นี้ หรือชั้นนอกที่ใกล้ที่สุดที่ยังมีอยู่ ใช้เมื่อโฟลเดอร์บนดิสก์หายไป */
export function nearestBinFolder(folders: readonly Folder[], id: string | null): string | null {
  const known = new Set(folders.map((f) => f.id));
  let at = id;
  while (at && !known.has(at)) at = at.slice(0, Math.max(0, at.lastIndexOf("\\"))) || null;
  return at;
}

/** ไฟล์ที่เลือกและไฟล์ทุกชั้นในโฟลเดอร์ที่เลือก พร้อมชื่อโฟลเดอร์นับจากโฟลเดอร์ที่เลือก */
export function chosenFiles(tree: Tree, files: readonly MediaRef[], selection: ReadonlySet<string>, folders: ReadonlySet<string>) {
  const places = new Map<string, string[]>();
  // เรียงจากชั้นนอก ถ้าเลือกทั้งโฟลเดอร์และโฟลเดอร์ข้างใน ได้โครงสร้างของชั้นนอก
  for (const chosen of innerFolders(tree, null).filter((f) => folders.has(f.id))) {
    const above = pathTo(tree, chosen.id).length - 1;
    for (const folder of [chosen, ...innerFolders(tree, chosen.id)]) {
      const names = pathTo(tree, folder.id).slice(above).map((f) => f.name);
      for (const id of folder.media) if (!places.has(id)) places.set(id, names);
    }
  }
  const chosen = files.filter((m) => selection.has(m.id) || places.has(m.id));
  return { ids: chosen.map((m) => m.id), folders: chosen.map((m) => places.get(m.id) ?? []) };
}
