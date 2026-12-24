import { useEffect, useState } from "react";
import { Button } from "../components/Button";
import { Modal } from "../components/Modal";
import { SettingsFields } from "../components/SettingsFields";
import type { Settings } from "../generated/Settings";
import type { VersionItem } from "../generated/VersionItem";
import { api } from "../services/api";
import { formatDateExact, formatDuration, TICKS_PER_SECOND } from "../services/format";
import { actions, useApp } from "../stores/app";

const close = () => useApp.setState({ dialog: null });

export function ProjectDialogs() {
  const dialog = useApp((s) => s.dialog);
  const settings = useApp((s) => s.view?.project.settings);
  if (!settings) return null;
  if (dialog === "settings") return <SettingsDialog current={settings} />;
  return dialog === "versions" ? <VersionsDialog /> : null;
}

function SettingsDialog({ current }: { current: Settings }) {
  const [value, setValue] = useState(current);
  const hasClips = useApp((s) => s.view?.project.tracks.some((t) => t.clips.length > 0));
  const { num, den } = value.frameRate;
  const newRate = num !== current.frameRate.num || den !== current.frameRate.den;
  return (
    <Modal title="แก้ค่าโปรเจกต์" onClose={close}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          close();
          void actions.changeSettings(value);
        }}
      >
        <SettingsFields value={value} onChange={setValue} />
        {newRate && hasClips && (
          <p className="mt-4 text-sm text-muted">
            คลิปบน Timeline จะอยู่ที่เวลาเดิม จุดตัดอาจขยับได้ไม่เกินครึ่งเฟรม เลิกทำได้ด้วย Ctrl+Z
          </p>
        )}
        <div className="mt-6 flex justify-end gap-2">
          <Button variant="quiet" onClick={close}>ยกเลิก</Button>
          <Button type="submit" variant="primary">ใช้ค่านี้</Button>
        </div>
      </form>
    </Modal>
  );
}

function VersionsDialog() {
  const [versions, setVersions] = useState<VersionItem[] | null>(null);
  useEffect(() => {
    api.projectVersions().then(setVersions, (e: unknown) => {
      close();
      actions.fail(e);
    });
  }, []);
  return (
    <Modal title="เวอร์ชันก่อนหน้า" onClose={close}>
      <p className="mt-2 text-sm text-muted">
        โปรแกรมเก็บไฟล์เดิมไว้ให้ทุกครั้งที่กดบันทึก สูงสุด 20 ครั้งล่าสุด
      </p>
      {versions?.length === 0 && <p className="mt-6 text-sm">ยังไม่มี จะเริ่มเก็บเมื่อบันทึกครั้งถัดไป</p>}
      <ul className="mt-4 max-h-80 overflow-auto text-sm">
        {versions?.map((v) => (
          <li key={v.savedAt} className="flex items-center gap-3 border-t border-line py-2">
            <div className="min-w-0 flex-1">
              <p className="font-medium">{formatDateExact(v.savedAt)}</p>
              <p className="text-muted">{`${v.clipCount} คลิป · ยาว ${formatDuration(v.seconds * TICKS_PER_SECOND)}`}</p>
            </div>
            <Button
              onClick={() => {
                close();
                void actions.restoreVersion(v.savedAt);
              }}
            >
              ใช้เวอร์ชันนี้
            </Button>
          </li>
        ))}
      </ul>
      <div className="mt-6 flex justify-end">
        <Button variant="quiet" onClick={close}>ปิด</Button>
      </div>
    </Modal>
  );
}
