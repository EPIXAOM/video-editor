import { useState } from "react";
import { Button, CommandButton } from "../components/Button";
import { DEFAULT_SETTINGS, FIELD, SettingsFields } from "../components/SettingsFields";
import { formatDate } from "../services/format";
import { actions, useApp } from "../stores/app";

export function StartScreen({ onDiagnostics }: { onDiagnostics: () => void }) {
  return (
    <main className="mx-auto grid h-full w-full max-w-5xl content-start gap-10 overflow-auto p-8 md:grid-cols-[22rem_1fr]">
      <NewProject />
      <div className="flex min-w-0 flex-col gap-8">
        <Recovery />
        <Recent />
        <div className="flex items-center gap-4">
          <CommandButton id="preferences" showLabel variant="normal" />
          <button type="button" onClick={onDiagnostics} className="text-sm text-muted underline hover:text-ink">
            ตรวจความพร้อมของเครื่อง
          </button>
        </div>
      </div>
    </main>
  );
}

function NewProject() {
  const [name, setName] = useState("");
  const [settings, setSettings] = useState(DEFAULT_SETTINGS);

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        void actions.newProject(name, settings);
      }}
    >
      <h1 className="text-xl font-semibold">สร้างโปรเจกต์ใหม่</h1>
      <label className="mt-5 block text-sm">
        ชื่อ
        <input value={name} onChange={(e) => setName(e.target.value)} placeholder="ไม่มีชื่อ" maxLength={120} autoFocus className={FIELD} />
      </label>
      <SettingsFields value={settings} onChange={setSettings} />
      <div className="mt-6 flex gap-2">
        <Button type="submit" variant="primary" className="flex-1">สร้างโปรเจกต์</Button>
        <CommandButton id="open" showLabel variant="normal" />
      </div>
    </form>
  );
}

function Recovery() {
  const items = useApp((s) => s.start?.recovery ?? NONE);
  if (items.length === 0) return null;
  return (
    <section aria-labelledby="recovery" className="rounded-lg border border-accent p-4">
      <h2 id="recovery" className="font-semibold">มีงานที่ยังไม่ได้บันทึก</h2>
      <p className="mt-1 text-sm text-muted">ครั้งก่อนโปรแกรมปิดไปโดยไม่ปกติ กู้คืนแล้วอย่าลืมกดบันทึก</p>
      <ul className="mt-3">
        {items.map((item) => (
          <li key={item.id} className="flex items-center gap-2 border-t border-line py-3 text-sm">
            <div className="min-w-0 flex-1">
              <p className="truncate font-medium" title={item.originalPath ?? undefined}>{item.name}</p>
              <p className="text-muted">{`${formatDate(item.savedAt)} · ${item.mediaCount} ไฟล์`}</p>
            </div>
            <Button variant="quiet" onClick={() => void actions.discardRecovery(item.id)}>ลบทิ้ง</Button>
            <Button variant="primary" onClick={() => void actions.recover(item.id)}>กู้คืน</Button>
          </li>
        ))}
      </ul>
    </section>
  );
}

const NONE: never[] = [];

function Recent() {
  const items = useApp((s) => s.start?.recent ?? NONE);
  return (
    <section aria-labelledby="recent">
      <h2 id="recent" className="font-semibold">เปิดล่าสุด</h2>
      {items.length === 0 ? (
        <p className="mt-2 text-sm text-muted">โปรเจกต์ที่บันทึกแล้วจะแสดงที่นี่</p>
      ) : (
        <ul className="mt-2">
          {items.map((item) => (
            <li key={item.path}>
              <button
                type="button" title={item.path} onClick={() => void actions.openRecent(item.path)}
                className="grid w-full grid-cols-[1fr_auto] gap-x-4 border-t border-line px-2 py-3 text-left text-sm hover:bg-panel"
              >
                <span className="truncate font-medium">{item.name}</span>
                <span className="text-muted">{formatDate(item.openedAt)}</span>
                <span className="col-span-2 truncate text-muted">{item.path}</span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
