import { useCallback, useEffect } from "react";
import { Fold } from "../components/Fold";
import { SETTING_FIELD, SettingRow, Switch } from "../components/SettingRow";
import { type Edit, EditContext } from "../editor/edit";
import type { VoiceSettings } from "../generated/VoiceSettings";
import { useApp } from "../stores/app";
import { usePreferences } from "../stores/preferences";
import { useVoice, voice } from "../stores/voice";
import { editChain } from "./chain";
import { FilterChain } from "./FilterPanel";
import { useAudio } from "./store";

export function DeviceSelect({ className = SETTING_FIELD }: { className?: string }) {
  const device = usePreferences((s) => s.value?.voice.device ?? null);
  const list = useVoice((s) => s.microphones);
  useEffect(() => {
    if (!list) void voice.loadMicrophones();
  }, [list]);
  const known = device === null || list?.some((m) => m.id === device);
  return (
    <select
      aria-label="ไมค์" value={device ?? ""} className={`min-w-0 ${className}`}
      onChange={(e) => void voice.change({ device: e.target.value || null })}
    >
      <option value="">ตามที่ตั้งไว้ใน Windows</option>
      {!known && <option value={device ?? ""}>ไมค์ที่เลือกไว้ (ไม่พบในเครื่องตอนนี้)</option>}
      {list?.map((m) => <option key={m.id} value={m.id}>{m.name}</option>)}
    </select>
  );
}

export function CountdownSelect({ className = SETTING_FIELD }: { className?: string }) {
  const value = usePreferences((s) => s.value?.voice.countdown ?? 0);
  return (
    <select aria-label="นับถอยหลังก่อนอัด" value={value} className={className} onChange={(e) => void voice.change({ countdown: Number(e.target.value) })}>
      {[...new Set([0, 3, 5, 10, value])].sort((a, b) => a - b).map((n) => <option key={n} value={n}>{n === 0 ? "ไม่นับ" : `${n} วินาที`}</option>)}
    </select>
  );
}

/** ค่าของการอัดเสียงในหน้าตั้งค่า รวมถึง Filter ที่ใส่ให้ track เสียงพากย์ใหม่ทุกครั้ง */
export function VoiceSettingsForm({ value }: { value: VoiceSettings }) {
  const sampleRate = useApp((s) => s.view?.project.settings.sampleRate ?? 48_000);
  const edit = useCallback<Edit>(async (command) => {
    const now = usePreferences.getState().value?.voice.filters ?? [];
    await voice.change({ filters: editChain(now, command, useAudio.getState().catalog?.filters ?? []) });
  }, []);
  return (
    <>
      <SettingRow label="ไมค์"><DeviceSelect className={`${SETTING_FIELD} max-w-64`} /></SettingRow>
      <SettingRow label="นับถอยหลังก่อนอัด"><CountdownSelect /></SettingRow>
      <SettingRow label="ปิดเสียง Timeline ระหว่างอัด" hint="เปิดไว้ถ้าไม่ได้ใส่หูฟัง ไมค์จะได้ไม่อัดเสียงจากลำโพง">
        <Switch checked={value.muteProject} onChange={(muteProject) => void voice.change({ muteProject })} />
      </SettingRow>
      <Fold id="voice-filters" title={`Filter เสียงพากย์${value.filters.length > 0 ? ` (${value.filters.length})` : ""}`}>
        <section aria-label="Filter เสียงพากย์" className="text-sm">
          <p className="text-xs text-muted">ใส่ให้แทร็กเสียงพากย์ใหม่ทุกครั้ง ปรับหรือปิดทีหลังได้ในหน้า Audio</p>
          <EditContext value={edit}>
            <FilterChain track={null} filters={value.filters} sampleRate={sampleRate} />
          </EditContext>
        </section>
      </Fold>
      <Fold id="voice-delay" title="เสียงที่อัดช้ากว่าภาพ" open={value.delayMs > 0}>
        <SettingRow label="ชดเชยไมค์ช้า (มิลลิวินาที)" hint="เช่น ไมค์ Bluetooth ให้เพิ่มทีละ 10">
          <input
            type="number" min={0} max={500} step={10} value={value.delayMs} className={`${SETTING_FIELD} w-24`}
            onChange={(e) => void voice.change({ delayMs: Math.max(0, Math.min(500, Math.round(e.target.valueAsNumber) || 0)) })}
          />
        </SettingRow>
      </Fold>
    </>
  );
}
