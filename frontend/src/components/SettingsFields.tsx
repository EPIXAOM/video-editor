import { useState } from "react";
import type { FrameRate } from "../generated/FrameRate";
import type { Settings } from "../generated/Settings";
import { formatFrameRate } from "../services/format";

const SIZES = [
  { label: "Full HD แนวนอน", width: 1920, height: 1080 },
  { label: "แนวตั้ง สำหรับมือถือ", width: 1080, height: 1920 },
  { label: "จัตุรัส", width: 1080, height: 1080 },
  { label: "2K แนวนอน", width: 2560, height: 1440 },
  { label: "4K แนวนอน", width: 3840, height: 2160 },
];
const RATES: FrameRate[] = [
  { num: 24000, den: 1001 }, { num: 24, den: 1 }, { num: 25, den: 1 }, { num: 30000, den: 1001 },
  { num: 30, den: 1 }, { num: 50, den: 1 }, { num: 60000, den: 1001 }, { num: 60, den: 1 },
];
export const FIELD = "mt-1 h-9 w-full rounded-md border border-line bg-base-bg px-3 text-sm";
export const DEFAULT_SETTINGS: Settings = {
  width: 1920, height: 1080, frameRate: { num: 30, den: 1 }, sampleRate: 48000,
};

const text = ({ num, den }: FrameRate) => `${num}/${den}`;

/** ใช้ทั้งตอนสร้างโปรเจกต์และตอนแก้ภายหลัง ต้องอยู่ใน form */
export function SettingsFields({ value, onChange }: { value: Settings; onChange: (value: Settings) => void }) {
  const known = SIZES.findIndex((s) => s.width === value.width && s.height === value.height);
  const [custom, setCustom] = useState(known < 0);
  const rates = RATES.some((r) => text(r) === text(value.frameRate)) ? RATES : [value.frameRate, ...RATES];
  return (
    <>
      <label className="mt-4 block text-sm">
        ขนาดภาพ
        <select
          value={custom ? SIZES.length : known} className={FIELD}
          onChange={(e) => {
            const size = SIZES[Number(e.target.value)];
            setCustom(!size);
            if (size) onChange({ ...value, width: size.width, height: size.height });
          }}
        >
          {SIZES.map((s, i) => (
            <option key={s.label} value={i}>{`${s.label} (${s.width}×${s.height})`}</option>
          ))}
          <option value={SIZES.length}>กำหนดเอง</option>
        </select>
      </label>
      {custom && (
        <div className="mt-3 grid grid-cols-2 gap-3">
          {(["width", "height"] as const).map((side) => (
            <label key={side} className="text-sm">
              {side === "width" ? "กว้าง" : "สูง"}
              <input
                type="number" min={16} max={8192} step={2} required value={value[side] || ""}
                onChange={(e) => onChange({ ...value, [side]: e.target.valueAsNumber || 0 })}
                className={FIELD}
              />
            </label>
          ))}
        </div>
      )}
      <div className="mt-4 grid grid-cols-2 gap-3">
        <label className="text-sm">
          เฟรมต่อวินาที
          <select
            value={text(value.frameRate)} className={FIELD}
            onChange={(e) => {
              const frameRate = rates.find((r) => text(r) === e.target.value);
              if (frameRate) onChange({ ...value, frameRate });
            }}
          >
            {rates.map((r) => <option key={text(r)} value={text(r)}>{formatFrameRate(r)}</option>)}
          </select>
        </label>
        <label className="text-sm">
          เสียง
          <select
            value={value.sampleRate} className={FIELD}
            onChange={(e) => onChange({ ...value, sampleRate: Number(e.target.value) })}
          >
            <option value={48000}>48 kHz</option>
            <option value={44100}>44.1 kHz</option>
          </select>
        </label>
      </div>
    </>
  );
}
