import { describe, expect, it } from "vitest";
// commands ใช้ store ที่อ่าน localStorage ตอนโหลด ซึ่งไม่มีใน Node
const saved = new Map<string, string>();
globalThis.localStorage = {
  getItem: (k: string) => saved.get(k) ?? null,
  setItem: (k: string, v: string) => void saved.set(k, v),
  removeItem: (k: string) => void saved.delete(k),
  clear: () => saved.clear(),
  key: () => null,
  length: 0,
};
const { commands } = await import("./commands");
const { applyShortcuts, assignKey, changedFromDefault, conflicts, currentKeys, defaultKeys, keyText, toKey } = await import("./shortcuts");

describe("shortcuts", () => {
  it("the defaults only share keys between commands that work in different situations", () => {
    expect([...conflicts(defaultKeys()).keys()]).toEqual([]);
  });

  it("reports both commands of a conflict", () => {
    const keys = { ...defaultKeys(), split: toKey({ code: "KeyF", ctrl: false, shift: false }) };
    const found = conflicts(keys);
    expect(found.get("split")).toEqual(["fullscreen"]);
    expect(found.get("fullscreen")).toEqual(["split"]);
  });

  it("moves a key from the command that had it, together with its follower", () => {
    const space = defaultKeys().play!;
    const { keys, taken } = assignKey(defaultKeys(), "split", space);
    expect(taken).toEqual(["play"]);
    expect([keys.split, keys.play, keys.pause]).toEqual([space, null, null]);
    expect(conflicts(keys).size).toBe(0);
    const back = assignKey(keys, "play", space);
    expect(back.taken).toEqual(["split"]);
    expect(back.keys.pause).toEqual(space);
    // คู่ที่ใช้คีย์ร่วมกันได้ไม่ถือว่าแย่งกัน
    expect(assignKey(defaultKeys(), "remove", defaultKeys().removeClips!).taken).toEqual([]);
  });

  it("stores only what differs from the defaults", () => {
    const keys = { ...defaultKeys(), split: toKey({ code: "KeyK", ctrl: true, shift: false }), toStart: null };
    expect(changedFromDefault(keys)).toEqual({ split: { code: "KeyK", ctrl: true, shift: false }, toStart: null });
    expect(changedFromDefault({ ...defaultKeys() })).toEqual({});
  });

  it("applies saved keys to the commands and drops saved keys that clash", () => {
    applyShortcuts({ split: { code: "KeyK", ctrl: false, shift: true }, toEnd: { code: "KeyF", ctrl: false, shift: false } });
    expect(commands.split.key?.text).toBe("Shift+K");
    // F ยังเป็นของเต็มจอ คีย์ที่บันทึกไว้ซึ่งชนจึงไม่ถูกใช้
    expect(commands.fullscreen.key?.text).toBe("F");
    expect(currentKeys().toEnd).toBeNull();
    applyShortcuts({});
    expect(commands.split.key?.text).toBe("S");
  });

  it("names keys the way they are printed", () => {
    expect(keyText("Comma", false, false)).toBe(",");
    expect(keyText("KeyV", true, true)).toBe("Ctrl+Shift+V");
    expect(keyText("Digit3", false, false)).toBe("3");
  });
});
