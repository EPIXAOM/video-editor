import { useEffect, useState } from "react";
import type { Clip } from "../generated/Clip";
import type { Effect } from "../generated/Effect";
import type { EffectCategory } from "../generated/EffectCategory";
import type { EffectKind } from "../generated/EffectKind";
import type { EffectSpec } from "../generated/EffectSpec";
import type { ParamSpec } from "../generated/ParamSpec";
import { animated, frameInClip, paramAt } from "../keyframes";
import { presets } from "../stores/presets";
import { type EffectCatalog, api } from "../services/api";
import { actions } from "../stores/app";
import { color } from "../stores/color";
import { usePlayer } from "../stores/player";
import { InterpolationField, KeyButton, type ParamBinding, ParamRow, digitsOf } from "./ParamRow";

export const CATEGORY_LABELS: Record<EffectCategory, string> = {
  blur: "เบลอ",
  sharpen: "ความคม",
  glow: "เรืองแสง",
  shadow: "เงา",
  distortion: "บิดภาพ",
  noise: "สัญญาณรบกวน",
  grain: "เกรน",
  vignette: "ขอบมืด",
  basicColor: "สีพื้นฐาน",
  grade: "ปรับสี",
  stylize: "สไตล์",
  transform: "พลิกและสะท้อน",
};

// รายการ Effect มาจาก Rust ครั้งเดียว ใช้ร่วมกันทุกหน้าจอ
let catalogRequest: Promise<EffectCatalog> | null = null;
let catalogValue: EffectCatalog | null = null;

export function useEffectCatalog(): EffectCatalog | null {
  const [value, setValue] = useState(catalogValue);
  useEffect(() => {
    if (catalogValue) return;
    catalogRequest ??= api.effectCatalog().then((c) => (catalogValue = c));
    let alive = true;
    catalogRequest.then((c) => alive && setValue(c)).catch(() => {
      catalogRequest = null;
    });
    return () => {
      alive = false;
    };
  }, []);
  return value;
}

export const specOf = (catalog: EffectCatalog, kind: EffectKind) => catalog.effects.find((e) => e.kind === kind);

export const paramOf = (effect: Effect, spec: ParamSpec) => effect.params[spec.key] ?? { value: spec.default };

/**
 * Effect ของคลิปภาพที่เลือก ทำงานจากบนลงล่าง ลำดับจึงเปลี่ยนภาพได้
 * เลือกหลายคลิป: เพิ่ม Effect ให้ทุกคลิปพร้อมกันได้ แต่ปรับค่าได้ทีละคลิป
 */
export function EffectsPanel({ clips }: { clips: Clip[] }) {
  const catalog = useEffectCatalog();
  const playhead = usePlayer((s) => s.frame);
  const [clip] = clips;
  if (!clip || !catalog) return null;
  const ids = clips.map((c) => c.id);
  const effects = clip.effects ?? [];
  const at = frameInClip(clip, playhead);
  return (
    <section aria-label="เอฟเฟกต์" className="mt-4 border-t border-line pt-3">
      <div className="flex items-center justify-between gap-2">
        <h3 className="font-semibold">เอฟเฟกต์</h3>
        <AddEffect catalog={catalog} onAdd={(kind) => void actions.editTimeline({ type: "addEffect", clips: ids, kind })} />
      </div>
      {clips.length > 1 ? (
        <p className="mt-2 text-xs text-muted">เลือกหลายคลิปอยู่ Effect ที่เพิ่มจะใส่ให้ทุกคลิป ปรับค่าได้เมื่อเลือกทีละคลิป</p>
      ) : effects.length === 0 ? (
        <p className="mt-2 text-xs text-muted">ยังไม่มี Effect เลือกจากปุ่ม “เพิ่ม Effect” ด้านบน</p>
      ) : (
        <>
          <p className="mt-1 text-xs text-muted">ทำงานจากบนลงล่าง สลับลำดับแล้วภาพเปลี่ยนได้</p>
          <ol className="mt-2 grid grid-cols-1 gap-2">
            {effects.map((effect, index) => {
              const spec = specOf(catalog, effect.kind);
              if (!spec) return null;
              return (
                <EffectCard
                  key={effect.id} effect={effect} spec={spec} intensity={catalog.intensity} clip={clip} at={at}
                  index={index} count={effects.length}
                />
              );
            })}
          </ol>
          <button
            type="button" className="mt-2 h-7 w-full rounded-md bg-raised text-xs hover:text-accent"
            onClick={() => presets.ask({ type: "save", clip: clip.id, name: "Effect ของฉัน" })}
          >
            บันทึกเป็น Preset
          </button>
        </>
      )}
    </section>
  );
}

function AddEffect({ catalog, onAdd }: { catalog: EffectCatalog; onAdd: (kind: EffectKind) => void }) {
  const groups = Object.entries(CATEGORY_LABELS).map(([category, label]) => ({
    label,
    effects: catalog.effects.filter((e) => e.category === category),
  })).filter((g) => g.effects.length > 0);
  return (
    <select
      aria-label="เพิ่ม Effect" value="" title="เพิ่ม Effect ไว้ท้ายรายการของคลิปที่เลือก"
      className="h-7 min-w-0 rounded-md bg-raised px-2 text-xs"
      onChange={(e) => {
        if (e.target.value) onAdd(e.target.value as EffectKind);
      }}
    >
      <option value="">+ เพิ่ม Effect</option>
      {groups.map((g) => (
        <optgroup key={g.label} label={g.label}>
          {g.effects.map((e) => <option key={e.kind} value={e.kind}>{e.label}</option>)}
        </optgroup>
      ))}
    </select>
  );
}

function EffectCard(props: {
  effect: Effect; spec: EffectSpec; intensity: ParamSpec; clip: Clip; at: number; index: number; count: number;
}) {
  const { effect, spec, clip, at, index, count } = props;
  const [open, setOpen] = useState(true);
  const target = { clip: clip.id, effect: effect.id };
  // ค่าสีมีหลายสิบค่า ปรับในหน้า Color ที่มีวงล้อและเส้นโค้ง
  const grade = effect.kind === "grade";
  const all = grade ? [props.intensity] : [props.intensity, ...spec.params];
  const changed = Object.keys(effect.curves ?? {}).length > 0 || [props.intensity, ...spec.params].some((p) => {
    const param = paramOf(effect, p);
    return animated(param) || param.value !== p.default;
  });
  const name = spec.label;
  return (
    <li
      aria-label={`Effect ${name}`}
      className={`min-w-0 rounded-md border border-line bg-panel/60 px-1.5 py-1.5 ${effect.enabled ? "" : "opacity-60"}`}
    >
      <div className="flex items-center gap-1">
        <input
          type="checkbox" checked={effect.enabled} aria-label={`เปิดใช้${name}`} title={effect.enabled ? "ปิด Effect นี้ชั่วคราว" : "เปิด Effect นี้"}
          className="size-4 shrink-0 accent-accent"
          onChange={(e) => void actions.editTimeline({ type: "setEffectEnabled", ...target, enabled: e.target.checked })}
        />
        <button
          type="button" aria-expanded={open} title={spec.description}
          className="min-w-0 flex-1 truncate text-left font-medium"
          onClick={() => setOpen(!open)}
        >
          {open ? "▾" : "▸"} {name}
        </button>
        <KeyButton label={`ย้าย${name}ขึ้น`} disabled={index === 0} onClick={() => void actions.editTimeline({ type: "moveEffect", ...target, to: index - 1 })}>↑</KeyButton>
        <KeyButton label={`ย้าย${name}ลง`} disabled={index === count - 1} onClick={() => void actions.editTimeline({ type: "moveEffect", ...target, to: index + 1 })}>↓</KeyButton>
        <KeyButton label={`คืนค่าเริ่มต้นทั้งหมดของ${name}`} disabled={!changed} onClick={() => void actions.editTimeline({ type: "resetEffect", ...target })}>↺</KeyButton>
        <KeyButton label={`ลบ${name}`} disabled={false} onClick={() => void actions.editTimeline({ type: "removeEffect", ...target })}>✕</KeyButton>
      </div>
      {open && (
        <div className="mt-1">
          {grade && (
            <button type="button" className="mb-1 h-7 w-full rounded-md bg-raised text-xs hover:text-accent" onClick={() => color.open(effect.id)}>
              ปรับในหน้า Color
            </button>
          )}
          {all.map((p) =>
            p.choices.length > 0 ? (
              <ChoiceRow key={p.key} spec={p} effect={effect} clip={clip} name={`${p.label}ของ${name}`} />
            ) : (
              <ParamRow key={p.key} binding={effectBinding(p, effect, clip, name)} clip={clip} at={at} />
            ),
          )}
          <InterpolationField
            clip={clip} at={at}
            params={all.filter((p) => p.choices.length === 0).map((p) => ({
              param: paramOf(effect, p),
              setInterpolation: (frame, interpolation) => ({ type: "setEffectInterpolation", ...target, key: p.key, frame, interpolation }),
            }))}
          />
        </div>
      )}
    </li>
  );
}

export function effectBinding(spec: ParamSpec, effect: Effect, clip: Clip, effectName: string): ParamBinding {
  const target = { clip: clip.id, effect: effect.id, key: spec.key };
  return {
    key: spec.key,
    label: spec.label,
    name: `${spec.label}ของ${effectName}`,
    unit: spec.unit,
    min: spec.min,
    max: spec.max,
    drag: spec.step,
    digits: digitsOf(spec.step),
    initial: spec.default,
    param: paramOf(effect, spec),
    set: (value, frame) => ({ type: "setEffectParam", ...target, value, frame }),
    toggle: (frame) => ({ type: "toggleEffectKeyframe", ...target, frame }),
    reset: () => ({ type: "resetEffect", clip: clip.id, effect: effect.id, key: spec.key }),
  };
}

function ChoiceRow({ spec, effect, clip, name }: { spec: ParamSpec; effect: Effect; clip: Clip; name: string }) {
  const value = Math.round(paramAt(paramOf(effect, spec), 0));
  return (
    <label className="flex items-center gap-1 py-0.5">
      <span className="min-w-0 flex-1 truncate text-muted">{spec.label}</span>
      <select
        aria-label={name} value={value} className="h-7 min-w-0 max-w-[9rem] rounded-md bg-raised px-1.5"
        onChange={(e) =>
          void actions.editTimeline({
            type: "setEffectParam", clip: clip.id, effect: effect.id, key: spec.key, value: Number(e.target.value), frame: 0,
          })}
      >
        {spec.choices.map((c, i) => <option key={c} value={i}>{c}</option>)}
      </select>
    </label>
  );
}
