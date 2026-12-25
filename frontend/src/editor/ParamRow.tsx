import { type CSSProperties, type PointerEvent, type ReactNode, useEffect, useRef, useState } from "react";
import type { Clip } from "../generated/Clip";
import type { Interpolation } from "../generated/Interpolation";
import type { Param } from "../generated/Param";
import type { TimelineCommand } from "../generated/TimelineCommand";
import { INTERPOLATIONS, animated, keyframeAt, paramAt } from "../keyframes";
import { startGesture } from "../services/gesture";
import { actions } from "../stores/app";
import { player } from "../stores/player";
import { useEdit } from "./edit";

/** ค่าหนึ่งค่าที่ปรับได้และมี Keyframe ได้ ใช้ทั้งค่าภาพและค่าของ Effect */
export interface ParamBinding {
  key: string;
  /** ข้อความสั้นหน้าช่อง */
  label: string;
  /** ชื่อเต็มสำหรับคำอธิบายปุ่มและโปรแกรมอ่านหน้าจอ */
  name: string;
  unit: string;
  min: number;
  max: number;
  /** ค่าที่เพิ่มต่อการลากหนึ่งพิกเซล */
  drag: number;
  /** จำนวนทศนิยมที่แสดงและเก็บ */
  digits: number;
  initial: number;
  param: Param;
  set: (value: number, frame: number) => TimelineCommand;
  /** ไม่ระบุถ้าค่านี้มี Keyframe ไม่ได้ */
  toggle?: (frame: number) => TimelineCommand;
  reset: () => TimelineCommand;
  /** แถบเลื่อนแบบ log สำหรับช่วงที่กว้างมาก */
  log?: boolean;
}

export const roundTo = (digits: number, value: number) => {
  const f = 10 ** digits;
  return Math.round(value * f) / f;
};

/** จำนวนทศนิยมจากขนาดขั้นของค่า */
export const digitsOf = (step: number) => (step >= 1 ? 0 : step >= 0.1 ? 1 : 2);

/**
 * แถวของค่าหนึ่งค่า ค่าที่แสดงคือค่า ณ `at` (Playhead หรือขอบคลิป)
 * ค่าที่มี Keyframe แล้ว แก้ที่ไหนจะได้ Keyframe ที่ตำแหน่งนั้น
 */
export function ParamRow({ binding, clip, at, slider = false, wide = false }: {
  binding: ParamBinding; clip: Pick<Clip, "start" | "duration">; at: number;
  /** หน่วยยาวหรือตัวเลขหลายหลัก เช่น 12000 Hz */
  wide?: boolean;
  /** แสดงแถบเลื่อนใต้แถว ข้อความคือสีของแถบแบบ CSS */
  slider?: boolean | string;
}) {
  const edit = useEdit();
  const b = binding;
  const param = b.param;
  const local = at - clip.start;
  const round = (v: number) => roundTo(b.digits, v);
  const value = round(paramAt(param, local));
  const key = keyframeAt(param, local);
  const [text, setText] = useState(String(value));
  const drag = useRef<{ x: number; from: number; gesture: ReturnType<typeof startGesture> } | null>(null);
  // ตำแหน่งที่ผู้ใช้เริ่มพิมพ์ ถ้า Playhead ย้ายระหว่างพิมพ์ ค่ายังไปที่ตำแหน่งเดิม
  // และถ้าไม่ได้พิมพ์อะไร การออกจากช่องจะไม่ส่งค่าเก่าไปทับตำแหน่งใหม่
  const typing = useRef<number | null>(null);
  useEffect(() => {
    if (typing.current === null) setText(String(value));
  }, [value]);

  const clamp = (v: number) => Math.min(b.max, Math.max(b.min, v));
  const commit = (v: number) => {
    const frame = typing.current;
    typing.current = null;
    if (frame === null) return;
    const before = round(paramAt(param, frame - clip.start));
    if (!Number.isFinite(v) || round(clamp(v)) === before) {
      setText(String(value));
      return;
    }
    void edit(b.set(round(clamp(v)), frame));
  };

  // ลากชื่อค่าไปซ้ายขวาเพื่อปรับ กด Shift ค้างไว้เพื่อปรับเร็วขึ้นสิบเท่า
  const onPointerDown = (e: PointerEvent<HTMLSpanElement>) => {
    if (e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { x: e.clientX, from: value, gesture: startGesture(edit) };
  };
  const onPointerMove = (e: PointerEvent<HTMLSpanElement>) => {
    const d = drag.current;
    if (!d) return;
    const next = round(clamp(d.from + (e.clientX - d.x) * b.drag * (e.shiftKey ? 10 : 1)));
    setText(String(next));
    d.gesture.send(b.set(next, at));
  };
  const onPointerUp = () => {
    void drag.current?.gesture.end();
    drag.current = null;
  };

  const frames = (param.keyframes ?? [])
    .map((k) => clip.start + k.frame)
    .filter((f) => f >= clip.start && f < clip.start + clip.duration);
  const previous = frames.filter((f) => f < at).at(-1);
  const next = frames.find((f) => f > at);
  const { toggle } = b;
  const isDefault = !animated(param) && param.value === b.initial;

  const row = (
    <div className="flex items-center gap-1 py-0.5">
      <span
        className="min-w-0 flex-1 cursor-ew-resize truncate select-none text-muted"
        title={`ลากซ้ายขวาเพื่อปรับ${b.name} (กด Shift เพื่อปรับเร็ว)`}
        onPointerDown={onPointerDown} onPointerMove={onPointerMove} onPointerUp={onPointerUp} onPointerCancel={onPointerUp}
      >
        {b.label}
      </span>
      <input
        type="number" step="any" min={b.min} max={b.max} value={text}
        aria-label={b.unit ? `${b.name} (${b.unit})` : b.name}
        className={`h-7 ${wide ? "w-20" : "w-16"} shrink-0 rounded-md bg-raised px-1.5 text-right tabular-nums`}
        onChange={(e) => {
          typing.current ??= at;
          setText(e.target.value);
        }}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === "Enter") commit(Number(text));
          if (e.key === "Escape") {
            typing.current = null;
            setText(String(value));
          }
        }}
        onBlur={() => commit(Number(text))}
      />
      <span className={`${wide ? "w-5" : "w-3"} shrink-0 text-xs text-muted`}>{b.unit.length <= 2 ? b.unit : ""}</span>
      {animated(param) && (
        <KeyButton label={`Keyframe ก่อนหน้าของ${b.name}`} disabled={previous === undefined} onClick={() => previous !== undefined && player.seek(previous)}>‹</KeyButton>
      )}
      {toggle && <button
        type="button" aria-label={`Keyframe ของ${b.name}`} aria-pressed={key !== undefined}
        title={key ? "ลบ Keyframe ที่ Playhead" : "เพิ่ม Keyframe ที่ Playhead ด้วยค่าปัจจุบัน"}
        className={`grid h-6 w-5 shrink-0 place-items-center rounded text-sm ${key ? "text-accent" : animated(param) ? "text-accent/60" : "text-muted"} hover:bg-raised`}
        onClick={() => void edit(toggle(at))}
      >
        {key ? "◆" : "◇"}
      </button>}
      {animated(param) && (
        <KeyButton label={`Keyframe ถัดไปของ${b.name}`} disabled={next === undefined} onClick={() => next !== undefined && player.seek(next)}>›</KeyButton>
      )}
      <KeyButton label={`คืนค่าเริ่มต้นของ${b.name}`} disabled={isDefault} onClick={() => void edit(b.reset())}>
        ↺
      </KeyButton>
    </div>
  );
  if (!slider) return row;
  return (
    <div className="pb-1.5">
      {row}
      <Slider
        value={value} min={b.min} max={b.max} step={b.drag} log={b.log ?? logarithmic(b)} valueText={`${value} ${b.unit}`} label={`แถบเลื่อน${b.name}`} track={typeof slider === "string" ? slider : undefined}
        command={(v) => b.set(round(v), at)} onReset={() => !isDefault && void edit(b.reset())}
      />
    </div>
  );
}

/** หูได้ยินความถี่และเวลาเป็นเท่าตัว ช่วงกว้างจึงใช้แถบแบบ log */
export const logarithmic = (b: { unit: string; min: number; max: number }) => (b.unit === "Hz" || b.unit === "ms") && b.min > 0 && b.max / b.min >= 10;

const STEPS = 1000;

/** ลากหนึ่งครั้งหรือกดลูกศรค้างหนึ่งครั้งเลิกทำได้ในครั้งเดียว ดับเบิลคลิกเพื่อคืนค่าเริ่มต้น */
export function Slider(props: {
  value: number; min: number; max: number; step: number; label: string; track: string | undefined;
  log?: boolean; vertical?: boolean; disabled?: boolean; valueText?: string;
  command: (value: number) => TimelineCommand; onReset: () => void;
}) {
  const edit = useEdit();
  const gesture = useRef<ReturnType<typeof startGesture> | null>(null);
  // ค่าระหว่างลาก หัวเลื่อนจึงไม่กระตุกกลับไปค่าที่ Rust ยังตอบไม่ถึง
  const [live, setLive] = useState<number | null>(null);
  const end = () => {
    const g = gesture.current;
    gesture.current = null;
    void g?.end().then(() => {
      if (!gesture.current) setLive(null);
    });
  };
  const { min, max, log } = props;
  const place = (v: number) => (log ? (Math.log(v / min) / Math.log(max / min)) * STEPS : v);
  const valueAt = (p: number) => (log ? min * (max / min) ** (p / STEPS) : p);
  return (
    <input
      type="range" aria-label={props.label} aria-valuetext={props.valueText} disabled={props.disabled} title="ลากเพื่อปรับ ดับเบิลคลิกเพื่อคืนค่าเริ่มต้น"
      min={log ? 0 : min} max={log ? STEPS : max} step={log ? 1 : props.step} value={place(live ?? props.value)}
      className={`value-slider block disabled:opacity-40 ${props.vertical ? "fader" : "w-full"}`} style={{ "--track": props.track } as CSSProperties}
      onChange={(e) => {
        const next = valueAt(Number(e.target.value));
        gesture.current ??= startGesture(edit);
        setLive(next);
        gesture.current.send(props.command(next));
      }}
      onPointerUp={end} onPointerCancel={end} onKeyUp={end} onBlur={end} onDoubleClick={props.onReset}
    />
  );
}

export function KeyButton(props: { label: string; disabled: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button" aria-label={props.label} title={props.label} disabled={props.disabled}
      className="grid h-6 w-5 shrink-0 place-items-center rounded text-muted hover:bg-raised disabled:opacity-25"
      onClick={props.onClick}
    >
      {props.children}
    </button>
  );
}

const DEFAULT_CURVE = { x1: 0.25, y1: 0.1, x2: 0.25, y2: 1 };

let gestureIds = 1_000_000;

/** ค่าที่ใช้ร่วมกันในช่องเลือกวิธีเปลี่ยนค่า */
export interface Keyed {
  param: Param;
  setInterpolation: (frame: number, interpolation: Interpolation) => TimelineCommand;
}

/** วิธีเปลี่ยนค่าจาก Keyframe ที่ Playhead ไปยัง Keyframe ถัดไป ใช้กับทุกค่าในรายการที่มี Keyframe ตรงนี้ */
export function InterpolationField({ params, clip, at }: { params: Keyed[]; clip: Clip; at: number }) {
  const local = at - clip.start;
  const keyed = params.filter((p) => keyframeAt(p.param, local));
  const [first] = keyed;
  const current = first ? keyframeAt(first.param, local)?.interpolation : undefined;
  if (!first || !current) return null;
  const apply = async (interpolation: Interpolation) => {
    const gesture = gestureIds++;
    for (const p of keyed) {
      await actions.editTimeline(p.setInterpolation(at, interpolation), gesture);
    }
  };
  return (
    <div className="mt-3 grid gap-2 border-t border-line pt-3">
      <label className="grid gap-1">
        <span className="text-xs text-muted">การเปลี่ยนค่าจาก Keyframe นี้ไปตัวถัดไป</span>
        <InterpolationSelect value={current} label="การเปลี่ยนค่าระหว่าง Keyframe" onChange={(i) => void apply(i)} />
      </label>
      {current.type === "bezier" && <CurveFields curve={current} onChange={(c) => void apply(c)} />}
    </div>
  );
}

export function InterpolationSelect({ value, label, mixed = false, disabled = false, onChange }: {
  value: Interpolation | null; label: string; mixed?: boolean; disabled?: boolean; onChange: (interpolation: Interpolation) => void;
}) {
  return (
    <select
      value={value?.type ?? ""} aria-label={label} title={label} disabled={disabled} className="h-8 rounded-md bg-raised px-2 disabled:opacity-40"
      onChange={(e) => {
        const type = e.target.value as Interpolation["type"];
        onChange(type === "bezier" ? { type, ...DEFAULT_CURVE } : ({ type } as Interpolation));
      }}
    >
      {!value && <option value="" disabled>{mixed ? "หลายแบบ" : "จังหวะ"}</option>}
      {INTERPOLATIONS.map((i) => <option key={i.type} value={i.type}>{i.label}</option>)}
    </select>
  );
}

function CurveFields({ curve, onChange }: {
  curve: Extract<Interpolation, { type: "bezier" }>;
  onChange: (curve: Interpolation) => void;
}) {
  const fields = [
    ["x1", 0, 1], ["y1", -2, 3], ["x2", 0, 1], ["y2", -2, 3],
  ] as const;
  return (
    <div role="group" aria-label="จุดควบคุมของเส้นโค้ง" className="grid grid-cols-4 gap-1">
      {fields.map(([name, min, max]) => (
        <label key={name} className="grid gap-0.5 text-center text-xs text-muted">
          {name}
          <input
            type="number" step={0.05} min={min} max={max} defaultValue={curve[name]} key={curve[name]} aria-label={`จุดควบคุม ${name}`}
            className="h-7 rounded bg-raised px-1 text-right text-sm text-ink tabular-nums"
            onKeyDown={(e) => e.stopPropagation()}
            onBlur={(e) => {
              const v = Math.min(max, Math.max(min, Number(e.target.value)));
              if (Number.isFinite(v) && v !== curve[name]) onChange({ ...curve, [name]: v });
            }}
          />
        </label>
      ))}
    </div>
  );
}
