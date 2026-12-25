import { RotateCcw, X } from "lucide-react";
import { useMemo, useState } from "react";
import { Button } from "../components/Button";
import { type AppCommand, commands } from "../commands";
import { assignKey, changedFromDefault, currentKeys, defaultKeys, FOLLOWS, type Key, type KeyMap, keyFromEvent } from "../shortcuts";
import { preferences, usePreferences } from "../stores/preferences";

const all = commands as Record<string, AppCommand>;
const ROWS = Object.keys(all).filter((id) => !(id in FOLLOWS));
const label = (id: string) => all[id]?.label ?? id;
const save = (keys: KeyMap) => void preferences.change({ shortcuts: changedFromDefault(keys) });

/** เปลี่ยนแล้วมีผลทันที คีย์ที่มีคำสั่งอื่นใช้อยู่ต้องยืนยันก่อนย้ายมา จึงไม่มีคีย์ซ้ำค้างอยู่ */
export function ShortcutsPane() {
  const saved = usePreferences((s) => s.value?.shortcuts);
  // `commands` ถูกเปลี่ยนก่อนค่าใน store เสมอ จึงอ่านคีย์ใหม่ได้เมื่อ `saved` เปลี่ยน
  const keys = useMemo(currentKeys, [saved]);
  const [listening, setListening] = useState<string | null>(null);
  const [search, setSearch] = useState("");
  const [warning, setWarning] = useState<{ id: string; text: string } | null>(null);
  const [asked, setAsked] = useState<{ id: string; key: Key; keys: KeyMap; taken: string[] } | null>(null);
  const [before, setBefore] = useState<KeyMap | null>(null);

  const apply = (next: KeyMap) => {
    setAsked(null);
    setBefore(null);
    save(next);
  };
  const assign = (id: string, key: Key | null) => {
    setListening(null);
    const next = assignKey(keys, id, key);
    if (key && next.taken.length > 0) setAsked({ id, key, ...next });
    else apply(next.keys);
  };

  const word = search.trim().toLowerCase();
  const shown = ROWS.filter((id) => `${label(id)} ${keys[id]?.text ?? ""}`.toLowerCase().includes(word));

  return (
    <div className="flex h-full flex-col text-sm">
      <div className="flex gap-2">
        <input
          type="search" value={search} placeholder="ค้นหาคำสั่งหรือคีย์" aria-label="ค้นหาคำสั่ง"
          className="h-9 min-w-0 flex-1 rounded-md border border-line bg-base-bg px-3 text-sm"
          onChange={(e) => setSearch(e.target.value)}
        />
        {before ? (
          <Button onClick={() => apply(before)}>เลิกคืนค่า</Button>
        ) : (
          <Button
            disabled={Object.keys(saved ?? {}).length === 0}
            onClick={() => {
              apply({ ...defaultKeys() });
              setBefore(keys);
            }}
          >
            คืนค่าเริ่มต้นทั้งหมด
          </Button>
        )}
      </div>
      <p className="mt-2 text-xs text-muted">คลิกที่คีย์แล้วกดคีย์ใหม่ ใช้ร่วมกับ Ctrl และ Shift ได้</p>
      <ul aria-label="รายการคีย์ลัด" className="mt-2 -mr-3 min-h-0 flex-1 overflow-y-auto pr-3">
        {shown.map((id) => {
          const key = keys[id] ?? null;
          const base = defaultKeys()[id] ?? null;
          const question = asked?.id === id ? asked : null;
          return (
            <li key={id} data-command={id} className="group rounded-md px-2 py-1 hover:bg-raised/50">
              <div className="flex items-center gap-1">
                <span className="min-w-0 flex-1">{label(id)}</span>
                {key && (
                  <Button
                    variant="quiet" className="w-8 px-0 text-muted opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
                    aria-label={`ไม่ใช้คีย์กับ ${label(id)}`} title="ไม่ใช้คีย์" onClick={() => assign(id, null)}
                  >
                    <X size={16} aria-hidden />
                  </Button>
                )}
                {key?.text !== base?.text && (
                  <Button
                    variant="quiet" className="w-8 px-0 text-muted" aria-label={`คืนค่าเดิมของ ${label(id)}`}
                    title={`คืนเป็น ${base?.text ?? "ไม่มีคีย์"}`} onClick={() => assign(id, base)}
                  >
                    <RotateCcw size={16} aria-hidden />
                  </Button>
                )}
                <button
                  type="button" aria-label={`คีย์ของ ${label(id)}`}
                  className={`h-8 min-w-24 rounded-md border px-2 tabular-nums ${listening === id ? "border-accent text-accent" : `border-line bg-base-bg hover:border-muted ${key ? "" : "text-muted"}`}`}
                  onClick={() => {
                    setWarning(null);
                    setAsked(null);
                    setListening(id);
                  }}
                  onBlur={() => setListening((l) => (l === id ? null : l))}
                  onKeyDown={(e) => {
                    if (listening !== id) return;
                    e.preventDefault();
                    e.stopPropagation();
                    const pressed = keyFromEvent(e);
                    if (pressed === "reserved") {
                      setWarning({ id, text: `${e.code === "Tab" ? "Tab" : "Esc"} ใช้เป็นคีย์ลัดไม่ได้` });
                      setListening(null);
                    } else if (pressed) assign(id, pressed);
                  }}
                >
                  {listening === id ? "กดคีย์…" : key?.text ?? "ไม่มี"}
                </button>
              </div>
              {warning?.id === id && <p role="status" className="py-1 text-xs text-bad">{warning.text}</p>}
              {question && (
                <div role="alert" className="mt-1 flex flex-wrap items-center justify-end gap-2 pb-1">
                  <span className="min-w-0 flex-1">{`${question.key.text} ใช้กับ ${question.taken.map(label).join(", ")} อยู่`}</span>
                  <Button autoFocus onClick={() => setAsked(null)}>ยกเลิก</Button>
                  <Button variant="primary" onClick={() => apply(question.keys)}>ย้ายมาใช้ที่นี่</Button>
                </div>
              )}
            </li>
          );
        })}
        {shown.length === 0 && <li className="py-6 text-center text-muted">ไม่พบคำสั่งหรือคีย์นี้</li>}
      </ul>
    </div>
  );
}
