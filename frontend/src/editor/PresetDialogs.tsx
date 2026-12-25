import { useState } from "react";
import { Button } from "../components/Button";
import { Modal } from "../components/Modal";
import { savableParts } from "../motion/lanes";
import { useApp } from "../stores/app";
import { presets, usePresets } from "../stores/presets";
import { allClips } from "../timeline/geometry";

const close = () => presets.ask(null);
const MAX_NAME = 60;

/** บอกให้ชัดว่ากำลังจะเก็บอะไรของคลิปนี้ */
function contents(id: string): string {
  const project = useApp.getState().view?.project;
  const { effects, motion } = savableParts(project && allClips(project).find((c) => c.id === id));
  const parts = [effects > 0 && `Effect ${effects} ตัว`, motion.length > 0 && `การเคลื่อนไหวของ${motion.join(" ")}`];
  return `เก็บ ${parts.filter(Boolean).join(" และ ")}`;
}

export function PresetDialogs() {
  const asking = usePresets((s) => s.asking);
  if (!asking) return null;
  if (asking.type === "name") return <NameDialog {...asking} />;
  if (asking.type === "delete" || asking.type === "confirmDelete") {
    const { name, note, confirm } = asking.type === "delete"
      ? { name: asking.preset.name, note: "คลิปที่ใช้ Preset นี้ไปแล้วไม่เปลี่ยน", confirm: () => presets.remove(asking.preset) }
      : { name: asking.name, note: asking.note, confirm: asking.onConfirm };
    return (
      <Modal title="ลบ Preset" onClose={close}>
        <p className="mt-3 text-sm">ลบ “{name}” ออกจากเครื่องนี้ เลิกทำไม่ได้ {note}</p>
        <div className="mt-6 flex justify-end gap-2">
          <Button variant="quiet" onClick={close}>ยกเลิก</Button>
          <Button
            variant="primary"
            onClick={() => {
              close();
              void confirm();
            }}
          >
            ลบ Preset นี้
          </Button>
        </div>
      </Modal>
    );
  }
  if (asking.type === "rename") {
    const { preset } = asking;
    return <NameDialog title="เปลี่ยนชื่อ Preset" initial={preset.name} submit="เปลี่ยนชื่อ" onSubmit={(name) => presets.rename(preset.id, name)} />;
  }
  return (
    <NameDialog
      title="บันทึกเป็น Preset" initial={asking.name} submit="บันทึก Preset"
      hint={`${asking.colorOnly ? "เก็บเฉพาะสีของคลิปนี้พร้อมเส้นโค้งและ Keyframe" : `${contents(asking.clip)} พร้อม Keyframe และจังหวะ`} อยู่ในแท็บ Preset ใช้ได้กับทุกโปรเจกต์ในเครื่องนี้`}
      onSubmit={(name) => presets.save(asking.clip, name, asking.colorOnly ?? false)}
    />
  );
}

function NameDialog({ title, hint, initial, submit, onSubmit }: {
  title: string; hint?: string; initial: string; submit: string; onSubmit: (name: string) => Promise<void>;
}) {
  const [name, setName] = useState(initial);
  return (
    <Modal title={title} onClose={close}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          close();
          void onSubmit(name);
        }}
      >
        {hint && <p className="mt-2 text-sm text-muted">{hint}</p>}
        <label className="mt-4 grid gap-1 text-sm">
          ชื่อ Preset
          <input
            autoFocus value={name} maxLength={MAX_NAME} className="h-9 rounded-md bg-raised px-3"
            onFocus={(e) => e.target.select()} onChange={(e) => setName(e.target.value)}
          />
        </label>
        <div className="mt-6 flex justify-end gap-2">
          <Button variant="quiet" onClick={close}>ยกเลิก</Button>
          <Button type="submit" variant="primary" disabled={name.trim() === ""}>{submit}</Button>
        </div>
      </form>
    </Modal>
  );
}
