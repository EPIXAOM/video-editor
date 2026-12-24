import { type ReactNode, useEffect, useState } from "react";
import { Button } from "../components/Button";
import { Modal } from "../components/Modal";
import type { Preferences } from "../generated/Preferences";
import type { PreviewQuality } from "../generated/PreviewQuality";
import { api } from "../services/api";
import { formatSize } from "../services/format";
import { attempt, useApp } from "../stores/app";
import { player, usePlayer } from "../stores/player";
import { preferences, usePreferences } from "../stores/preferences";

const FIELD = "h-9 rounded-md border border-line bg-base-bg px-2 text-sm";
const LIMITS = [5, 10, 20, 50, 100, 200];
export const QUALITY: Record<PreviewQuality, string> = { full: "เต็ม", half: "1/2", quarter: "1/4" };

export function PreferencesDialog() {
  const open = useApp((s) => s.dialog === "preferences");
  const value = usePreferences((s) => s.value);
  if (!open || !value) return null;
  return <Dialog value={value} />;
}

function Dialog({ value }: { value: Preferences }) {
  const close = () => useApp.setState({ dialog: null });
  const [used, setUsed] = useState<number | null>(null);
  const delay = usePlayer((s) => s.audioDelayMs);
  const ready = usePreferences((s) => s.proxies.ready);
  useEffect(() => {
    api.cacheSize().then(setUsed, () => {});
  }, [ready, value.cacheGigabytes]);
  const limits = [...new Set([...LIMITS, value.cacheGigabytes])].sort((a, b) => a - b);

  return (
    <Modal title="ตั้งค่าโปรแกรม" onClose={close}>
      <p className="mt-1 text-sm text-muted">ใช้กับทุกโปรเจกต์ในเครื่องนี้ มีผลทันที</p>

      <h3 className="mt-5 text-sm font-semibold">Preview</h3>
      <Row label="คุณภาพ" hint="ลดลงถ้าภาพกระตุก ไม่มีผลกับไฟล์ที่ส่งออก">
        <QualitySelect />
      </Row>
      <Row label="ใช้ Proxy" hint="เล่นจากสำเนาขนาดเล็ก การส่งออกใช้ไฟล์ต้นฉบับเสมอ">
        <Check checked={value.useProxy} onChange={(useProxy) => void preferences.change({ useProxy })} />
      </Row>
      <Row label="สร้าง Proxy ให้เอง" hint="สำหรับวิดีโอที่ใหญ่กว่า Full HD ใช้พื้นที่ราว 3.6 GB ต่อชั่วโมง">
        <Check checked={value.autoProxy} onChange={(autoProxy) => void preferences.change({ autoProxy })} />
      </Row>
      <Row label="ชดเชยเสียงช้า (มิลลิวินาที)" hint="ถ้าได้ยินเสียงช้ากว่าภาพ ให้เพิ่มทีละ 10">
        <input
          type="number" min={0} max={500} step={10} value={delay} className={`${FIELD} w-24`}
          onChange={(e) => player.setAudioDelay(e.target.valueAsNumber)}
        />
      </Row>

      <h3 className="mt-5 text-sm font-semibold">ตัดต่อ</h3>
      <Row label="ความยาวภาพนิ่งจาก Freeze Frame" hint="ใช้กับภาพที่แทรกด้วย Shift+F ปรับทีละคลิปได้ด้วยการลากขอบ">
        <select
          value={value.freezeSeconds} className={FIELD}
          onChange={(e) => void preferences.change({ freezeSeconds: Number(e.target.value) })}
        >
          {[...new Set([1, 2, 3, 5, 10, value.freezeSeconds])].sort((a, b) => a - b).map((n) => (
            <option key={n} value={n}>{`${n} วินาที`}</option>
          ))}
        </select>
      </Row>

      <h3 className="mt-5 text-sm font-semibold">คีย์ลัด</h3>
      <div className="mt-2 flex items-center justify-between gap-4 border-t border-line pt-2 text-sm">
        <span>
          {Object.keys(value.shortcuts).length === 0 ? "ใช้ค่าเริ่มต้นทั้งหมด" : `เปลี่ยนไว้ ${Object.keys(value.shortcuts).length} คำสั่ง`}
          <span className="block text-muted">ใช้กับปุ่มลัดทั้งโปรแกรม</span>
        </span>
        <Button onClick={() => useApp.setState({ dialog: "shortcuts" })}>ปรับคีย์ลัด</Button>
      </div>

      <h3 className="mt-5 text-sm font-semibold">ไฟล์ชั่วคราว</h3>
      <Row label="ใช้พื้นที่ไม่เกิน" hint="Proxy, Waveform และภาพตัวอย่าง ถ้าเกิน ไฟล์ที่ไม่ได้ใช้นานสุดถูกลบก่อน">
        <select
          value={value.cacheGigabytes} className={FIELD}
          onChange={(e) => void preferences.change({ cacheGigabytes: Number(e.target.value) })}
        >
          {limits.map((n) => <option key={n} value={n}>{`${n} GB`}</option>)}
        </select>
      </Row>
      <div className="flex items-center justify-between gap-4 border-t border-line py-3 text-sm">
        <p data-testid="cache-size">
          {used === null ? "กำลังนับขนาด" : `ใช้อยู่ ${formatSize(used)}`}
          <span className="block text-muted">ลบได้โดยงานไม่หาย โปรแกรมสร้างใหม่เมื่อต้องใช้</span>
        </p>
        <Button disabled={!used} onClick={() => void attempt(async () => setUsed(await api.clearCache()))}>
          ลบไฟล์ชั่วคราว
        </Button>
      </div>

      <div className="mt-4 flex justify-end">
        <Button variant="primary" onClick={close}>เสร็จ</Button>
      </div>
    </Modal>
  );
}

function Row({ label, hint, children }: { label: string; hint: string; children: ReactNode }) {
  return (
    <label className="mt-2 flex items-center justify-between gap-4 border-t border-line pt-2 text-sm">
      <span>
        {label}
        <span className="block text-muted">{hint}</span>
      </span>
      {children}
    </label>
  );
}

function Check({ checked, onChange }: { checked: boolean; onChange: (checked: boolean) => void }) {
  return (
    <input
      type="checkbox" checked={checked} className="size-5 shrink-0 accent-accent"
      onChange={(e) => onChange(e.target.checked)}
    />
  );
}

export function QualitySelect({ className = FIELD }: { className?: string }) {
  const quality = usePreferences((s) => s.value?.quality);
  if (!quality) return null;
  return (
    <select
      value={quality} aria-label="คุณภาพ Preview" title="คุณภาพ Preview" className={className}
      onChange={(e) => void preferences.change({ quality: e.target.value as PreviewQuality })}
    >
      {Object.entries(QUALITY).map(([key, text]) => <option key={key} value={key}>{text}</option>)}
    </select>
  );
}
