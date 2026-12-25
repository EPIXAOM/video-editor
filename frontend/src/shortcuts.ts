import { type AppCommand, type CommandId, commands } from "./commands";
import type { Shortcut } from "./generated/Shortcut";

export type Key = NonNullable<AppCommand["key"]>;
export type KeyMap = Record<string, Key | null>;

// store ของโปรแกรมนำเข้าไฟล์นี้ก่อน `commands` จะสร้างเสร็จ จึงอ่านเมื่อใช้ ไม่อ่านตอนโหลดไฟล์
const all = () => commands as Record<string, AppCommand>;
let defaults: KeyMap | null = null;

/** ค่าเริ่มต้นตาม §18 อ่านครั้งแรกก่อนเปลี่ยนคีย์ใด ๆ */
export function defaultKeys(): KeyMap {
  defaults ??= currentKeys();
  return defaults;
}

/** คำสั่งที่ใช้คีย์เดียวกันได้ เพราะทำงานคนละสถานการณ์ เช่นเล่นกับหยุด ลบไฟล์กับลบคลิป */
const SHARED: CommandId[][] = [["play", "pause"], ["remove", "removeClips"]];
/** คู่ของคำสั่งที่ตามกันเสมอ จึงแสดงแถวเดียว */
export const FOLLOWS: Partial<Record<CommandId, CommandId>> = { pause: "play" };
/** ใช้ปิดหน้าต่างและออกจากเต็มจอ */
const RESERVED = new Set(["Escape", "Tab"]);
const MODIFIERS = /^(Control|Shift|Alt|Meta|OS)(Left|Right)?$/;

const NAMES: Record<string, string> = {
  Space: "Space", ArrowLeft: "←", ArrowRight: "→", ArrowUp: "↑", ArrowDown: "↓", Comma: ",", Period: ".",
  Slash: "/", Semicolon: ";", Quote: "'", BracketLeft: "[", BracketRight: "]", Backslash: "\\", Minus: "-",
  Equal: "=", Backquote: "`", Delete: "Delete", Backspace: "Backspace", Enter: "Enter", Home: "Home", End: "End",
  PageUp: "Page Up", PageDown: "Page Down", Insert: "Insert",
};

export function keyText(code: string, ctrl: boolean, shift: boolean): string {
  const name = NAMES[code] ?? code.replace(/^Key/, "").replace(/^Digit/, "").replace(/^Numpad/, "Num ");
  return `${ctrl ? "Ctrl+" : ""}${shift ? "Shift+" : ""}${name}`;
}

export function toKey(shortcut: Shortcut): Key {
  const { code, ctrl, shift } = shortcut;
  return { code, ctrl, shift, text: keyText(code, ctrl, shift) };
}

/** null คือยังกดคีย์ไม่ครบ เช่นกดแค่ Ctrl ส่วน "reserved" คือคีย์ที่โปรแกรมใช้เองเสมอ */
export function keyFromEvent(event: KeyboardEvent | React.KeyboardEvent): Key | "reserved" | null {
  if (MODIFIERS.test(event.code) || event.altKey || event.metaKey) return null;
  if (RESERVED.has(event.code)) return "reserved";
  return toKey({ code: event.code, ctrl: event.ctrlKey, shift: event.shiftKey });
}

const same = (a: Key, b: Key) => a.code === b.code && !!a.ctrl === !!b.ctrl && !!a.shift === !!b.shift;
const allowed = (a: string, b: string) => SHARED.some((group) => group.includes(a as CommandId) && group.includes(b as CommandId));

/** คำสั่งที่ชนกับแต่ละคำสั่ง */
export function conflicts(keys: KeyMap): Map<string, string[]> {
  const found = new Map<string, string[]>();
  const ids = Object.keys(keys);
  for (const a of ids) {
    for (const b of ids) {
      const [ka, kb] = [keys[a], keys[b]];
      if (a === b || !ka || !kb || !same(ka, kb) || allowed(a, b)) continue;
      found.set(a, [...(found.get(a) ?? []), b]);
    }
  }
  return found;
}

/** ตั้งคีย์ให้คำสั่ง และเอาออกจากคำสั่งอื่นที่ใช้คีย์นั้นอยู่ `taken` คือคำสั่งที่เสียคีย์ */
export function assignKey(keys: KeyMap, id: string, key: Key | null): { keys: KeyMap; taken: string[] } {
  const next = { ...keys };
  // คำสั่งที่ตามกันเสมอใช้คีย์เดียวกัน
  const put = (command: string, value: Key | null) => {
    next[command] = value;
    for (const [follower, leader] of Object.entries(FOLLOWS)) if (leader === command) next[follower] = value;
  };
  put(id, key);
  const lost = (conflicts(next).get(id) ?? []).map((other) => FOLLOWS[other as CommandId] ?? other);
  const taken = [...new Set(lost)];
  for (const other of taken) put(other, null);
  return { keys: next, taken };
}

export function currentKeys(): KeyMap {
  return Object.fromEntries(Object.entries(all()).map(([id, c]) => [id, c.key ?? null]));
}

/** เก็บเฉพาะที่ต่างจากค่าเริ่มต้น โปรแกรมรุ่นใหม่ที่เปลี่ยนค่าเริ่มต้นจึงมีผลกับคำสั่งที่ผู้ใช้ไม่ได้แตะ */
export function changedFromDefault(keys: KeyMap): Record<string, Shortcut | null> {
  const changed: Record<string, Shortcut | null> = {};
  for (const [id, key] of Object.entries(keys)) {
    const base = defaultKeys()[id] ?? null;
    if (key === null ? base === null : base !== null && same(key, base)) continue;
    changed[id] = key && { code: key.code, ctrl: !!key.ctrl, shift: !!key.shift };
  }
  return changed;
}

/** ปุ่ม เมนู และคีย์ลัดอ่านจาก `commands` จึงเปลี่ยนที่นี่ที่เดียว */
export function applyShortcuts(saved: Record<string, Shortcut | null>) {
  const keys = { ...defaultKeys() };
  for (const [id, shortcut] of Object.entries(saved)) {
    if (id in keys) keys[id] = shortcut && toKey(shortcut);
  }
  // ค่าที่บันทึกไว้ชนกันได้ถ้าแก้ไฟล์เอง ให้คำสั่งที่ไม่ได้เปลี่ยนใช้ค่าเริ่มต้นต่อ ส่วนที่ชนไม่มีคีย์
  for (const [id, others] of conflicts(keys)) {
    if (id in saved && others.length > 0) keys[id] = null;
  }
  for (const [id, key] of Object.entries(keys)) all()[id]!.key = key ?? undefined;
}
