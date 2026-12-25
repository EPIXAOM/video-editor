import { AlignCenter, AlignLeft, AlignRight, Bold, Italic, type LucideIcon, TriangleAlert } from "lucide-react";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { Button } from "../components/Button";
import type { Align } from "../generated/Align";
import type { Clip } from "../generated/Clip";
import type { FrameRate } from "../generated/FrameRate";
import type { Text } from "../generated/Text";
import type { TextMotion } from "../generated/TextMotion";
import type { TextPatch } from "../generated/TextPatch";
import type { TimelineCommand } from "../generated/TimelineCommand";
import { startGesture } from "../services/gesture";
import { actions, useApp } from "../stores/app";
import { FALLBACK_FONT, texts, useText, useTextBox } from "../stores/text";
import { ParamRow } from "./ParamRow";

const MAX_CHARS = 2000;

type NumberKey = {
  [K in keyof Text]: Text[K] extends number ? K : never;
}[keyof Text];

interface NumberInfo {
  label: string;
  name: string;
  unit: string;
  min: number;
  max: number;
  step: number;
  initial: number;
  log?: boolean;
}

/** ช่วงที่ใช้งานจริง แคบกว่าหรือเท่ากับช่วงที่ Rust ยอมรับใน crates/core/src/text.rs */
const NUMBERS = {
  size: { label: "ขนาด", name: "ขนาดตัวอักษร", unit: "px", min: 8, max: 1000, step: 1, initial: 96, log: true },
  lineSpacing: { label: "ระยะบรรทัด", name: "ระยะบรรทัด", unit: "%", min: 50, max: 300, step: 1, initial: 100 },
  wrap: { label: "ความกว้างบรรทัด", name: "ความกว้างบรรทัด", unit: "%", min: 5, max: 100, step: 1, initial: 90 },
  outlineWidth: { label: "ความหนา", name: "ความหนาของขอบ", unit: "px", min: 0, max: 100, step: 0.5, initial: 0 },
  shadowOpacity: { label: "ความเข้ม", name: "ความเข้มของเงา", unit: "%", min: 0, max: 100, step: 1, initial: 0 },
  shadowDistance: { label: "ระยะห่าง", name: "ระยะห่างของเงา", unit: "px", min: 0, max: 200, step: 1, initial: 6 },
  shadowAngle: { label: "ทิศทาง", name: "ทิศทางของเงา", unit: "°", min: -360, max: 360, step: 1, initial: 135 },
  shadowSoftness: { label: "ความนุ่ม", name: "ความนุ่มของเงา", unit: "px", min: 0, max: 200, step: 1, initial: 6 },
  backgroundOpacity: { label: "ความทึบ", name: "ความทึบของพื้นหลัง", unit: "%", min: 0, max: 100, step: 1, initial: 0 },
  backgroundPadding: { label: "ระยะขอบ", name: "ระยะขอบของพื้นหลัง", unit: "px", min: 0, max: 300, step: 1, initial: 24 },
  backgroundRadius: { label: "มุมมน", name: "มุมมนของพื้นหลัง", unit: "px", min: 0, max: 300, step: 1, initial: 0 },
} satisfies Partial<Record<NumberKey, NumberInfo>>;

export const MOTIONS: { value: TextMotion; label: string }[] = [
  { value: "none", label: "ไม่มี" },
  { value: "fade", label: "จาง" },
  { value: "up", label: "เลื่อนขึ้น" },
  { value: "down", label: "เลื่อนลง" },
  { value: "left", label: "เลื่อนไปซ้าย" },
  { value: "right", label: "เลื่อนไปขวา" },
  { value: "pop", label: "ขยาย" },
  { value: "type", label: "พิมพ์ทีละตัว" },
];
/** ตอนออกเล่นย้อนกลับ ทิศทางที่เห็นจึงตรงข้ามกับตอนเข้า */
const EXITS: { value: TextMotion; label: string }[] = [
  { value: "none", label: "ไม่มี" },
  { value: "fade", label: "จาง" },
  { value: "down", label: "เลื่อนขึ้น" },
  { value: "up", label: "เลื่อนลง" },
  { value: "right", label: "เลื่อนไปซ้าย" },
  { value: "left", label: "เลื่อนไปขวา" },
  { value: "pop", label: "ย่อ" },
  { value: "type", label: "ลบทีละตัว" },
];

const ALIGNS: { value: Align; label: string; icon: LucideIcon }[] = [
  { value: "left", label: "ชิดซ้าย", icon: AlignLeft },
  { value: "center", label: "กึ่งกลาง", icon: AlignCenter },
  { value: "right", label: "ชิดขวา", icon: AlignRight },
];

/** เนื้อหา รูปแบบ และ Animation ของคลิปข้อความ ค่าที่แสดงเป็นของคลิปแรก การแก้มีผลกับทุกคลิปที่เลือก */
export function TextPanel({ clips, rate }: { clips: Clip[]; rate: FrameRate }) {
  const [clip] = clips;
  const text = clip?.text;
  const box = useTextBox(text);
  useEffect(() => void texts.loadFonts(), []);
  if (!clip || !text) return null;
  const ids = clips.map((c) => c.id);
  const change = (patch: TextPatch) => ({ type: "setText", clips: ids, patch }) as const;
  const set = (patch: TextPatch) => void actions.editTimeline(change(patch));
  const number = (key: keyof typeof NUMBERS) => {
    const info: NumberInfo = NUMBERS[key];
    return (
      <ParamRow
        key={key} clip={clip} at={clip.start} slider
        binding={{
          ...info, key, drag: info.step, digits: info.step < 1 ? 1 : 0, param: { value: text[key] },
          set: (value) => change({ [key]: value }), reset: () => change({ [key]: info.initial }),
        }}
      />
    );
  };
  const colour = (key: "color" | "outlineColor" | "shadowColor" | "backgroundColor", name: string) => (
    <ColorRow key={`${clip.id}-${key}`} name={name} value={text[key]} change={(value) => change({ [key]: value })} />
  );
  const motion = (edge: "enter" | "exit") => {
    const label = edge === "enter" ? "ตอนเข้า" : "ตอนออก";
    const key = `${edge}Duration` as const;
    const fps = rate.num / rate.den;
    return (
      <>
        <label className="flex items-center gap-2 py-0.5">
          <span className="flex-1 text-muted">{label}</span>
          <select
            value={text[edge]} aria-label={`Animation ${label}`} className="h-8 rounded-md bg-raised px-2"
            onChange={(e) => set({ [edge]: e.target.value as TextMotion })}
          >
            {(edge === "enter" ? MOTIONS : EXITS).map((m) => <option key={m.value} value={m.value}>{m.label}</option>)}
          </select>
        </label>
        {text[edge] !== "none" && (
          <ParamRow
            clip={clip} at={clip.start} slider
            binding={{
              key, label: "ความยาว", name: `ความยาว Animation ${label}`, unit: "s", min: 0.1, max: 10, drag: 0.05, digits: 2,
              initial: 0.5, param: { value: text[key] / fps },
              set: (value) => change({ [key]: Math.max(1, Math.round(value * fps)) }),
              reset: () => change({ [key]: Math.max(1, Math.round(0.5 * fps)) }),
            }}
          />
        )}
      </>
    );
  };
  return (
    <section aria-label="ข้อความ" className="mt-4 border-t border-line pt-3">
      <div className="flex items-center justify-between">
        <h3 className="font-semibold">ข้อความ</h3>
        {clips.length === 1 && (
          <button type="button" className="h-7 rounded bg-raised px-2 text-xs" onClick={() => texts.askSave(clip.id)}>
            บันทึกเป็นแบบข้อความ
          </button>
        )}
      </div>
      {clips.length === 1
        ? <ContentField key={clip.id} value={text.content} change={(content) => change({ content })} />
        : <p className="mt-2 text-xs text-muted">รูปแบบที่แก้มีผลกับข้อความทั้ง {clips.length} คลิป เลือกคลิปเดียวเพื่อแก้เนื้อหา</p>}
      {box?.clipped && (
        <Warning>ข้อความใหญ่กว่าภาพ ส่วนที่ล้นจะถูกตัด ลดขนาดตัวอักษรหรือแบ่งข้อความ</Warning>
      )}
      <FontField value={text.font} onChange={(font) => set({ font })} />
      <div className="mt-2 flex items-center gap-1">
        <Toggle label="ตัวหนา" icon={Bold} on={text.bold} onClick={() => set({ bold: !text.bold })} />
        <Toggle label="ตัวเอียง" icon={Italic} on={text.italic} onClick={() => set({ italic: !text.italic })} />
        <span className="mx-1 h-5 w-px bg-line" />
        {ALIGNS.map((a) => (
          <Toggle key={a.value} label={a.label} icon={a.icon} on={text.align === a.value} onClick={() => set({ align: a.value })} />
        ))}
      </div>
      <div className="mt-2">
        {colour("color", "สีตัวอักษร")}
        {(["size", "lineSpacing", "wrap"] as const).map(number)}
      </div>
      <Group title="ขอบ">
        {number("outlineWidth")}
        {text.outlineWidth > 0 && colour("outlineColor", "สีขอบ")}
      </Group>
      <Group title="เงา">
        {number("shadowOpacity")}
        {text.shadowOpacity > 0 && (
          <>
            {colour("shadowColor", "สีเงา")}
            {(["shadowDistance", "shadowAngle", "shadowSoftness"] as const).map(number)}
          </>
        )}
      </Group>
      <Group title="พื้นหลัง">
        {number("backgroundOpacity")}
        {text.backgroundOpacity > 0 && (
          <>
            {colour("backgroundColor", "สีพื้นหลัง")}
            {(["backgroundPadding", "backgroundRadius"] as const).map(number)}
          </>
        )}
      </Group>
      <Group title="Animation">
        {motion("enter")}
        {motion("exit")}
      </Group>
    </section>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div role="group" aria-label={`${title}ของข้อความ`} className="mt-3 border-t border-line pt-2">
      <h4 className="mb-1 text-xs text-muted">{title}</h4>
      {children}
    </div>
  );
}

function Warning({ children }: { children: ReactNode }) {
  return (
    <p role="alert" className="mt-2 flex items-start gap-2 text-xs text-bad">
      <TriangleAlert size={14} aria-hidden className="mt-0.5 shrink-0" />
      <span>{children}</span>
    </p>
  );
}

function Toggle({ label, icon: Icon, on, onClick }: { label: string; icon: LucideIcon; on: boolean; onClick: () => void }) {
  return (
    <Button
      variant="quiet" aria-label={label} title={label} aria-pressed={on} onClick={onClick}
      className={`w-9 px-0 ${on ? "bg-raised text-accent" : "text-muted"}`}
    >
      <Icon size={18} aria-hidden />
    </Button>
  );
}

/** ทุกตัวที่พิมพ์เห็นบนจอทันที และเลิกทำได้ทีเดียวต่อการเข้ามาพิมพ์หนึ่งครั้ง */
export function ContentField({ value, change, label = "เนื้อหาข้อความ", rows = 3, className = "mt-2 resize-y px-3 py-2 leading-relaxed" }: {
  value: string; change: (content: string) => TimelineCommand; label?: string; rows?: number; className?: string;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const gesture = useRef<ReturnType<typeof startGesture> | null>(null);
  return (
    <textarea
      {...(label === "เนื้อหาข้อความ" ? { "data-text-content": true } : {})} aria-label={label} rows={rows} maxLength={MAX_CHARS} spellCheck={false}
      value={draft ?? value} placeholder="พิมพ์ข้อความ"
      className={`block w-full rounded-md border border-line bg-base-bg ${className}`}
      onChange={(e) => {
        gesture.current ??= startGesture();
        setDraft(e.target.value);
        gesture.current.send(change(e.target.value));
      }}
      onKeyDown={(e) => {
        if (e.key === "Escape") e.currentTarget.blur();
      }}
      onBlur={() => {
        const done = gesture.current;
        gesture.current = null;
        void (done?.end() ?? Promise.resolve()).then(() => setDraft(null));
      }}
    />
  );
}

function FontField({ value, onChange }: { value: string; onChange: (font: string) => void }) {
  const fonts = useText((s) => s.fonts);
  const missing = useApp((s) => s.missingFonts.has(value));
  const known = fonts?.some((f) => f.name === value);
  const options = (thai: boolean) => fonts?.filter((f) => f.thai === thai).map((f) => (
    <option key={f.name} value={f.name} style={{ fontFamily: `"${f.name}"` }}>{f.name}</option>
  ));
  return (
    <>
      <label className="mt-2 grid gap-1">
        <span className="text-xs text-muted">ฟอนต์</span>
        <select value={value} aria-label="ฟอนต์" className="h-9 w-full rounded-md bg-raised px-2" onChange={(e) => onChange(e.target.value)}>
          {!known && <option value={value}>{missing ? `${value} (ไม่มีในเครื่องนี้)` : value}</option>}
          {fonts && <optgroup label="มีอักษรไทย">{options(true)}</optgroup>}
          {fonts && <optgroup label="ไม่มีอักษรไทย (อักษรไทยใช้ฟอนต์อื่นแทน)">{options(false)}</optgroup>}
        </select>
      </label>
      {missing && (
        <Warning>
          ไม่พบฟอนต์ “{value}” ในเครื่องนี้ จึงแสดงและส่งออกด้วย {FALLBACK_FONT} แทน ติดตั้งฟอนต์นี้หรือเลือกฟอนต์อื่น
        </Warning>
      )}
    </>
  );
}

function ColorRow({ name, value, change }: { name: string; value: string; change: (value: string) => Parameters<ReturnType<typeof startGesture>["send"]>[0] }) {
  const [draft, setDraft] = useState<string | null>(null);
  const gesture = useRef<ReturnType<typeof startGesture> | null>(null);
  return (
    <label className="flex items-center gap-2 py-1">
      <span className="flex-1 text-muted">{name}</span>
      <span className="text-xs text-muted tabular-nums">{(draft ?? value).toUpperCase()}</span>
      <input
        type="color" aria-label={name} value={draft ?? value} className="h-7 w-10 cursor-pointer rounded border border-line bg-raised p-0.5"
        onChange={(e) => {
          gesture.current ??= startGesture();
          setDraft(e.target.value);
          gesture.current.send(change(e.target.value));
        }}
        onBlur={() => {
          const done = gesture.current;
          gesture.current = null;
          void (done?.end() ?? Promise.resolve()).then(() => setDraft(null));
        }}
      />
    </label>
  );
}
