import { HardDrive, Keyboard, type LucideIcon, Mic, SlidersHorizontal, X } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { VoiceSettingsForm } from "../audio/VoiceSettingsForm";
import { Button } from "../components/Button";
import { Fold } from "../components/Fold";
import { Modal } from "../components/Modal";
import { Segments, SETTING_FIELD, SettingRow, Switch } from "../components/SettingRow";
import type { AssetList } from "../generated/AssetList";
import type { Preferences } from "../generated/Preferences";
import type { PreviewQuality } from "../generated/PreviewQuality";
import { api } from "../services/api";
import { formatSize } from "../services/format";
import { attempt, type PreferencesTab, useApp } from "../stores/app";
import { player, usePlayer } from "../stores/player";
import { preferences, usePreferences } from "../stores/preferences";
import { AssetManager } from "./AssetManager";
import { ShortcutsPane } from "./ShortcutsPane";

const LIMITS = [5, 10, 20, 50, 100, 200];
export const QUALITY: Record<PreviewQuality, string> = { full: "เต็ม", half: "1/2", quarter: "1/4" };

const TABS: { id: PreferencesTab; label: string; icon: LucideIcon; pane: (value: Preferences) => ReactNode }[] = [
  { id: "general", label: "ทั่วไป", icon: SlidersHorizontal, pane: (value) => <General value={value} /> },
  { id: "voice", label: "เสียงพากย์", icon: Mic, pane: (value) => <VoiceSettingsForm value={value.voice} /> },
  { id: "shortcuts", label: "คีย์ลัด", icon: Keyboard, pane: () => <ShortcutsPane /> },
  { id: "storage", label: "พื้นที่และ Proxy", icon: HardDrive, pane: (value) => <Storage value={value} /> },
];

export function PreferencesDialog() {
  const open = useApp((s) => s.dialog === "preferences");
  const value = usePreferences((s) => s.value);
  if (!open || !value) return null;
  return <Dialog value={value} />;
}

function Dialog({ value }: { value: Preferences }) {
  const chosen = useApp((s) => s.preferencesTab);
  const tab = TABS.find((t) => t.id === chosen) ?? TABS[0]!;
  const close = () => useApp.setState({ dialog: null });
  const choose = (id: PreferencesTab) => useApp.setState({ preferencesTab: id });
  return (
    <Modal title="ตั้งค่าโปรแกรม" onClose={close} paned>
      <div className="grid h-full grid-cols-[12rem_minmax(0,1fr)]">
        <div className="flex flex-col bg-base-bg p-3">
          <h2 className="px-3 pt-2 pb-4 font-semibold">ตั้งค่าโปรแกรม</h2>
          <div
            role="tablist" aria-label="หมวดการตั้งค่า" aria-orientation="vertical" className="flex flex-col gap-1"
            onKeyDown={(e) => {
              const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
              if (!step) return;
              e.preventDefault();
              const next = (TABS.indexOf(tab) + step + TABS.length) % TABS.length;
              choose(TABS[next]!.id);
              (e.currentTarget.children[next] as HTMLElement).focus();
            }}
          >
            {TABS.map(({ id, label, icon: Icon }) => (
              <button
                key={id} type="button" role="tab" aria-selected={tab.id === id} tabIndex={tab.id === id ? 0 : -1} autoFocus={tab.id === id}
                className={`flex h-10 items-center gap-3 rounded-md px-3 text-left text-sm ${tab.id === id ? "bg-raised text-ink" : "text-muted hover:text-ink"}`}
                onClick={() => choose(id)}
              >
                <Icon size={18} aria-hidden />{label}
              </button>
            ))}
          </div>
          <p className="mt-auto px-3 pb-2 text-xs text-muted">มีผลทันทีกับทุกโปรเจกต์</p>
        </div>
        <div role="tabpanel" aria-label={tab.label} className="flex min-h-0 min-w-0 flex-col">
          <div className="flex items-center justify-between py-3 pr-3 pl-6">
            <h3 className="text-lg font-semibold">{tab.label}</h3>
            <Button variant="quiet" aria-label="ปิด" title="ปิด (Esc)" className="w-9 px-0" onClick={close}><X size={18} aria-hidden /></Button>
          </div>
          <div key={tab.id} className="min-h-0 flex-1 overflow-y-auto px-6 pb-6 text-sm">{tab.pane(value)}</div>
        </div>
      </div>
    </Modal>
  );
}

function General({ value }: { value: Preferences }) {
  const delay = usePlayer((s) => s.audioDelayMs);
  return (
    <>
      <div className="flex min-h-12 items-center justify-between gap-6 py-1.5 text-sm">
        <span>คุณภาพภาพขณะตัดต่อ<span className="block text-xs text-muted">ลดลงถ้าภาพกระตุก ไม่มีผลกับไฟล์ที่ส่งออก</span></span>
        <Segments label="คุณภาพภาพขณะตัดต่อ" value={value.quality} options={QUALITY} onChange={(quality) => void preferences.change({ quality })} />
      </div>
      <SettingRow label="ความยาวภาพนิ่ง" hint="ภาพที่แทรกด้วย Freeze Frame ลากขอบเพื่อปรับทีละคลิปได้">
        <select
          value={value.freezeSeconds} className={SETTING_FIELD}
          onChange={(e) => void preferences.change({ freezeSeconds: Number(e.target.value) })}
        >
          {[...new Set([1, 2, 3, 5, 10, value.freezeSeconds])].sort((a, b) => a - b).map((n) => (
            <option key={n} value={n}>{`${n} วินาที`}</option>
          ))}
        </select>
      </SettingRow>
      <Fold id="sound-delay" title="เสียงไม่ตรงกับภาพ" open={delay > 0}>
        <SettingRow label="ชดเชยเสียงช้า (มิลลิวินาที)" hint="ถ้าได้ยินเสียงช้ากว่าภาพ ให้เพิ่มทีละ 10">
          <input
            type="number" min={0} max={500} step={10} value={delay} className={`${SETTING_FIELD} w-24`}
            onChange={(e) => player.setAudioDelay(e.target.valueAsNumber)}
          />
        </SettingRow>
      </Fold>
    </>
  );
}

const summary = ({ files }: AssetList) =>
  files.length === 0 ? "ยังไม่มีไฟล์" : `${files.length} ไฟล์ · ${formatSize(files.reduce((sum, f) => sum + f.sizeBytes, 0))}`;

function Storage({ value }: { value: Preferences }) {
  const [used, setUsed] = useState<number | null>(null);
  const [assets, setAssets] = useState<AssetList | null>(null);
  const [managing, setManaging] = useState(false);
  const ready = usePreferences((s) => s.proxies.ready);
  useEffect(() => {
    api.cacheSize().then(setUsed, () => {});
  }, [ready, value.cacheGigabytes]);
  useEffect(() => {
    if (!managing) api.projectAssets().then(setAssets, () => {});
  }, [managing]);
  if (managing) return <AssetManager onBack={() => setManaging(false)} />;
  const limits = [...new Set([...LIMITS, value.cacheGigabytes])].sort((a, b) => a - b);
  const percent = Math.min(100, ((used ?? 0) / (value.cacheGigabytes * 1024 ** 3)) * 100);
  return (
    <>
      <div className="mb-3 rounded-md bg-base-bg p-4 text-sm">
        <div className="flex items-center justify-between gap-4">
          <p data-testid="cache-size">
            {used === null ? "กำลังนับขนาด" : `ใช้อยู่ ${formatSize(used)} จาก ${value.cacheGigabytes} GB`}
            <span className="block text-xs text-muted">ไฟล์ชั่วคราว ลบได้โดยงานไม่หาย</span>
          </p>
          <Button disabled={!used} onClick={() => void attempt(async () => setUsed(await api.clearCache()))}>ลบไฟล์ชั่วคราว</Button>
        </div>
        <div aria-hidden className="mt-3 h-1.5 overflow-hidden rounded-full bg-raised">
          <div className="h-full rounded-full bg-muted" style={{ width: `${percent}%` }} />
        </div>
      </div>
      <SettingRow label="ใช้พื้นที่ไม่เกิน" hint="ถ้าเกิน ไฟล์ชั่วคราวที่ไม่ได้ใช้นานสุดถูกลบก่อน">
        <select
          value={value.cacheGigabytes} className={SETTING_FIELD}
          onChange={(e) => void preferences.change({ cacheGigabytes: Number(e.target.value) })}
        >
          {limits.map((n) => <option key={n} value={n}>{`${n} GB`}</option>)}
        </select>
      </SettingRow>
      <div className="flex min-h-12 items-center justify-between gap-6 py-1.5 text-sm">
        <span data-testid="assets-size">
          เสียงที่อัดและภาพนิ่ง
          <span className="block text-xs text-muted">{assets ? summary(assets) : "กำลังค้นหาไฟล์"}</span>
        </span>
        <Button disabled={!assets?.files.length} onClick={() => setManaging(true)}>จัดการไฟล์</Button>
      </div>
      <SettingRow label="เล่นด้วย Proxy" hint="ลื่นขึ้นเพราะใช้สำเนาขนาดเล็ก การส่งออกใช้ไฟล์จริงเสมอ">
        <Switch checked={value.useProxy} onChange={(useProxy) => void preferences.change({ useProxy })} />
      </SettingRow>
      <SettingRow label="สร้าง Proxy ให้เอง" hint="วิดีโอที่ใหญ่กว่า Full HD ใช้พื้นที่ราว 3.6 GB ต่อชั่วโมง">
        <Switch checked={value.autoProxy} onChange={(autoProxy) => void preferences.change({ autoProxy })} />
      </SettingRow>
    </>
  );
}

export function QualitySelect({ className = SETTING_FIELD }: { className?: string }) {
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
