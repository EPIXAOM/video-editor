import { useMemo, useState } from "react";
import { Button } from "../components/Button";
import { Modal } from "../components/Modal";
import { type AppCommand, commands } from "../commands";
import {
  changedFromDefault, conflicts, currentKeys, defaultKeys, FOLLOWS, type Key, type KeyMap, keyFromEvent,
} from "../shortcuts";
import { useApp } from "../stores/app";
import { preferences } from "../stores/preferences";

const all = commands as Record<string, AppCommand>;
const ROWS = Object.keys(all).filter((id) => !(id in FOLLOWS));

export function ShortcutsDialog() {
  const open = useApp((s) => s.dialog === "shortcuts");
  if (!open) return null;
  return <Editor />;
}

function Editor() {
  const [keys, setKeys] = useState<KeyMap>(currentKeys);
  const [listening, setListening] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const [warning, setWarning] = useState<string | null>(null);
  const clashes = useMemo(() => conflicts(keys), [keys]);
  const close = () => useApp.setState({ dialog: "preferences" });

  const assign = (id: string, key: Key | null) => {
    const next = { ...keys, [id]: key };
    // คำสั่งที่ตามกันเสมอใช้คีย์เดียวกัน
    for (const [follower, leader] of Object.entries(FOLLOWS)) if (leader === id) next[follower] = key;
    setKeys(next);
    setListening(null);
  };

  const save = () => {
    if (clashes.size > 0) return;
    void preferences.change({ shortcuts: changedFromDefault(keys) }).then(close);
  };

  const label = (id: string) => all[id]?.label ?? id;
  const shown = ROWS.filter((id) => {
    const text = `${label(id)} ${keys[id]?.text ?? ""}`.toLowerCase();
    return text.includes(search.trim().toLowerCase());
  });
  const pairs = [...clashes.keys()].filter((id) => !(id in FOLLOWS)).length;

  return (
    <Modal title="คีย์ลัด" onClose={close}>
      <p className="mt-1 text-sm text-muted">คลิกที่คีย์แล้วกดคีย์ใหม่ ใช้ Ctrl และ Shift ร่วมได้ ใช้ Esc และ Tab ไม่ได้</p>
      <input
        type="search" value={search} placeholder="ค้นหาคำสั่งหรือคีย์" aria-label="ค้นหาคำสั่ง"
        className="mt-3 h-9 w-full rounded-md border border-line bg-base-bg px-2 text-sm"
        onChange={(e) => setSearch(e.target.value)}
      />
      <ul aria-label="รายการคีย์ลัด" className="mt-2 max-h-[50vh] overflow-y-auto text-sm">
        {shown.map((id) => {
          const key = keys[id] ?? null;
          const others = clashes.get(id)?.filter((o) => !(o in FOLLOWS)) ?? [];
          const changed = JSON.stringify(key) !== JSON.stringify(defaultKeys()[id] ?? null);
          return (
            <li key={id} className="flex items-center gap-2 border-t border-line py-1.5" data-command={id}>
              <span className="min-w-0 flex-1">
                {label(id)}
                {others.length > 0 && (
                  <span role="alert" className="block text-bad">ชนกับ {others.map(label).join(", ")}</span>
                )}
              </span>
              <button
                type="button" aria-label={`คีย์ของ ${label(id)}`}
                className={`h-8 min-w-24 rounded-md border px-2 tabular-nums ${listening === id ? "border-accent text-accent" : others.length > 0 ? "border-bad" : "border-line"}`}
                onClick={() => {
                  setWarning(null);
                  setListening(id);
                }}
                onBlur={() => setListening((l) => (l === id ? null : l))}
                onKeyDown={(e) => {
                  if (listening !== id) return;
                  e.preventDefault();
                  e.stopPropagation();
                  const pressed = keyFromEvent(e);
                  if (pressed === "reserved") {
                    setWarning(`${e.code === "Tab" ? "Tab" : "Esc"} ใช้เป็นคีย์ลัดไม่ได้`);
                    setListening(null);
                  } else if (pressed) assign(id, pressed);
                }}
              >
                {listening === id ? "กดคีย์…" : key?.text ?? "ไม่มี"}
              </button>
              <Button variant="quiet" className="px-2" disabled={key === null} aria-label={`ไม่ใช้คีย์กับ ${label(id)}`} onClick={() => assign(id, null)}>
                ไม่ใช้
              </Button>
              <Button variant="quiet" className="px-2" disabled={!changed} aria-label={`คืนค่าเดิมของ ${label(id)}`} onClick={() => assign(id, defaultKeys()[id] ?? null)}>
                ค่าเดิม
              </Button>
            </li>
          );
        })}
      </ul>
      {warning && <p role="status" className="mt-2 text-sm text-bad">{warning}</p>}
      <div className="mt-4 flex items-center gap-2">
        <Button variant="quiet" onClick={() => setKeys({ ...defaultKeys() })}>คืนค่าเริ่มต้นทั้งหมด</Button>
        <span className="flex-1 text-right text-sm text-bad" role="status">
          {pairs > 0 && `มีคีย์ชนกัน ${pairs} คำสั่ง แก้ก่อนบันทึก`}
        </span>
        <Button onClick={close}>ยกเลิก</Button>
        <Button variant="primary" disabled={pairs > 0} onClick={save}>บันทึก</Button>
      </div>
    </Modal>
  );
}
