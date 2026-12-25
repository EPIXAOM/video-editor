import { CopyPlus, Pencil, Trash2, Upload } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { useShallow } from "zustand/react/shallow";
import { Button } from "../components/Button";
import type { Edge } from "../generated/Edge";
import type { EffectPreset } from "../generated/EffectPreset";
import type { Project } from "../generated/Project";
import { actions, useApp } from "../stores/app";
import { presets, usePresets } from "../stores/presets";
import { CATEGORY_LABELS, specOf, useEffectCatalog } from "./EffectsPanel";
import { motionLabels, savableParts } from "../motion/lanes";
import { KeyButton } from "./ParamRow";

type Tab = "effects" | "transitions" | "presets";
const TABS: { id: Tab; label: string }[] = [
  { id: "effects", label: "Effect" }, { id: "transitions", label: "Transition" }, { id: "presets", label: "Preset" },
];

const visualIds = (project: Project | undefined, chosen: ReadonlySet<string>) =>
  (project?.tracks ?? []).filter((t) => t.kind === "visual").flatMap((t) => t.clips).filter((c) => chosen.has(c.id)).map((c) => c.id);

/** รายการ Effect, Transition และ Preset คลิกแล้วใส่ให้คลิปภาพที่เลือก */
export function EffectBrowser() {
  const [tab, setTab] = useState<Tab>("effects");
  const project = useApp((s) => s.view?.project);
  const chosen = useApp((s) => s.clips);
  const ids = visualIds(project, chosen);
  return (
    <section aria-label="รายการเอฟเฟกต์" className="flex h-full flex-col bg-panel text-sm">
      <div role="tablist" aria-label="ชนิดของรายการ" className="flex border-b border-line">
        {TABS.map((t) => (
          <button
            key={t.id} type="button" role="tab" aria-selected={tab === t.id}
            className={`h-9 flex-1 ${tab === t.id ? "bg-raised text-ink" : "text-muted hover:text-ink"}`}
            onClick={() => setTab(t.id)}
          >
            {t.label}
          </button>
        ))}
      </div>
      <p className="border-b border-line px-3 py-2 text-xs text-muted">
        {ids.length > 0 ? `คลิกเพื่อใส่ให้ ${ids.length} คลิปที่เลือก` : "เลือกคลิปภาพบน Timeline ก่อน จึงใส่ได้"}
      </p>
      <div className="min-h-0 flex-1 overflow-auto p-3">
        {tab === "effects" ? <Effects ids={ids} /> : tab === "transitions" ? <Transitions ids={ids} /> : <Presets ids={ids} />}
      </div>
    </section>
  );
}

function Item({ label, description, disabled, onClick }: { label: string; description: string; disabled: boolean; onClick: () => void }) {
  return (
    <button
      type="button" disabled={disabled} aria-label={`ใส่ ${label}`} title={description}
      className="rounded-md border border-line px-2 py-1.5 text-left hover:border-muted disabled:opacity-50 disabled:hover:border-line"
      onClick={onClick}
    >
      <span className="block truncate">{label}</span>
      <span className="line-clamp-2 text-xs text-muted">{description}</span>
    </button>
  );
}

const Grid = ({ children }: { children: ReactNode }) => (
  <div className="grid grid-cols-[repeat(auto-fill,minmax(8.5rem,1fr))] gap-2">{children}</div>
);

function Effects({ ids }: { ids: string[] }) {
  const catalog = useEffectCatalog();
  return Object.entries(CATEGORY_LABELS).map(([category, label]) => {
    const effects = catalog?.effects.filter((e) => e.category === category) ?? [];
    if (effects.length === 0) return null;
    return (
      <section key={category} aria-label={label} className="mb-4">
        <h3 className="mb-1.5 text-xs text-muted">{label}</h3>
        <Grid>
          {effects.map((e) => (
            <Item
              key={e.kind} label={e.label} description={e.description} disabled={ids.length === 0}
              onClick={() => void actions.editTimeline({ type: "addEffect", clips: ids, kind: e.kind })}
            />
          ))}
        </Grid>
      </section>
    );
  });
}

function Transitions({ ids }: { ids: string[] }) {
  const catalog = useEffectCatalog();
  const [edge, setEdge] = useState<Edge>("start");
  return (
    <>
      <label className="mb-3 flex items-center justify-between gap-2">
        <span className="text-muted">ใส่ที่</span>
        <select value={edge} aria-label="ใส่ Transition ที่" className="h-7 rounded-md bg-raised px-2" onChange={(e) => setEdge(e.target.value as Edge)}>
          <option value="start">ต้นคลิป</option>
          <option value="end">ท้ายคลิป</option>
        </select>
      </label>
      <Grid>
        {catalog?.transitions.map((t) => (
          <Item
            key={t.kind} label={t.label} description={t.description} disabled={ids.length === 0}
            onClick={() => void actions.editTimeline({ type: "setTransition", clips: ids, edge, kind: t.kind })}
          />
        ))}
      </Grid>
      <p className="mt-3 text-xs text-muted">
        ถ้ามีคลิปติดกัน Transition จะคร่อมจุดตัดและใช้ภาพของทั้งสองคลิป Fade In อยู่ที่ต้นคลิปและ Fade Out อยู่ที่ท้ายคลิปเสมอ
      </p>
    </>
  );
}

function Presets({ ids }: { ids: string[] }) {
  const { replace, keepPlace, placement } = usePresets(useShallow(({ replace, keepPlace, placement }) => ({ replace, keepPlace, placement })));
  const project = useApp((s) => s.view?.project);
  const [only] = ids;
  const clip = ids.length === 1 ? project?.tracks.flatMap((t) => t.clips).find((c) => c.id === only) : undefined;
  const parts = savableParts(clip);
  const savable = parts.effects > 0 || parts.motion.length > 0;
  return (
    <PresetList
      ids={ids} savable={savable} saveHint={savable ? "เก็บ Effect และการเคลื่อนไหวของคลิปที่เลือก" : "เลือกหนึ่งคลิปที่มี Effect หรือ Keyframe ก่อน"}
      onSave={() => clip && presets.ask({ type: "save", clip: clip.id, name: "Effect ของฉัน" })}
      empty="ยังไม่มี Preset ใส่ Effect หรือทำการเคลื่อนไหวด้วย Keyframe แล้วกด “บันทึกจากคลิปนี้” หรือนำเข้าไฟล์ .vefx"
      onApply={(preset) => void presets.apply(preset, ids)}
    >
      <label className="mt-3 flex items-center gap-2">
        <input type="checkbox" className="size-4 accent-accent" checked={replace} onChange={(e) => presets.setReplace(e.target.checked)} />
        แทนที่ Effect เดิมของคลิป
      </label>
      <label className="mt-2 flex items-center gap-2" title="ภาพที่ย่อหรือย้ายไว้แล้วจะเคลื่อนไหวรอบจุดเดิม ปิดไว้เพื่อใช้ตำแหน่งและขนาดเหมือนตอนสร้าง">
        <input type="checkbox" className="size-4 accent-accent" checked={keepPlace} onChange={(e) => presets.setKeepPlace(e.target.checked)} />
        คงตำแหน่งและขนาดของคลิปไว้
      </label>
      <label className="mt-2 flex items-center justify-between gap-2">
        <span className="text-muted">วาง Keyframe</span>
        <select value={placement} aria-label="วาง Keyframe ที่" className="h-7 min-w-0 rounded-md bg-raised px-2" onChange={(e) => presets.setPlacement(e.target.value as typeof placement)}>
          <option value="start">ที่ต้นคลิป</option>
          <option value="end">ให้จบที่ท้ายคลิป</option>
          <option value="playhead">เริ่มที่ Playhead</option>
          <option value="stretch">ยืดให้เต็มคลิป</option>
        </select>
      </label>
    </PresetList>
  );
}

/** รายการ Preset พร้อมปุ่มบันทึกและนำเข้า ใช้ทั้งหน้า Effects และหน้า Color */
export function PresetList({ ids, only, savable, saveHint, onSave, empty, onApply, children }: {
  ids: string[]; only?: (preset: EffectPreset) => boolean; savable: boolean; saveHint: string; onSave: () => void;
  empty: string; onApply: (preset: EffectPreset) => void; children: ReactNode;
}) {
  const all = usePresets((s) => s.presets);
  const list = only ? all?.filter(only) : all;
  useEffect(() => void presets.load(), []);
  return (
    <>
      <div className="flex flex-wrap gap-2">
        <Button disabled={!savable} title={saveHint} onClick={onSave}>บันทึกจากคลิปนี้</Button>
        <Button onClick={() => void presets.import()}>นำเข้าไฟล์</Button>
      </div>
      {children}
      {list?.length === 0 && <p className="mt-4 text-muted">{empty}</p>}
      <ul className="mt-3 grid grid-cols-1 gap-2">
        {list?.map((p) => <PresetRow key={p.id} preset={p} ids={ids} onApply={() => onApply(p)} />)}
      </ul>
    </>
  );
}

function PresetRow({ preset, ids, onApply }: { preset: EffectPreset; ids: string[]; onApply: () => void }) {
  const catalog = useEffectCatalog();
  const chain = catalog ? preset.effects.map((e) => specOf(catalog, e.kind)?.label).join(" → ") : "";
  const moving = motionLabels(preset.motion).join(" ");
  const names = [moving && `เคลื่อนไหว: ${moving}`, chain].filter(Boolean).join(" · ");
  const { name } = preset;
  return (
    <li aria-label={`Preset ${name}`} className="min-w-0 rounded-md border border-line p-2">
      <button
        type="button" disabled={ids.length === 0} aria-label={`ใช้ Preset ${name}`} title={names}
        className="block w-full text-left hover:text-accent disabled:opacity-50 disabled:hover:text-ink"
        onClick={onApply}
      >
        <span className="block truncate font-medium">{name}</span>
        <span className="block truncate text-xs text-muted">{names}</span>
      </button>
      <div className="mt-1 flex gap-1">
        <KeyButton label={`เปลี่ยนชื่อ Preset ${name}`} disabled={false} onClick={() => presets.ask({ type: "rename", preset })}><Pencil size={14} aria-hidden /></KeyButton>
        <KeyButton label={`ทำสำเนา Preset ${name}`} disabled={false} onClick={() => void presets.duplicate(preset.id)}><CopyPlus size={14} aria-hidden /></KeyButton>
        <KeyButton label={`ส่งออก Preset ${name}`} disabled={false} onClick={() => void presets.export(preset.id)}><Upload size={14} aria-hidden /></KeyButton>
        <KeyButton label={`ลบ Preset ${name}`} disabled={false} onClick={() => presets.ask({ type: "delete", preset })}><Trash2 size={14} aria-hidden /></KeyButton>
      </div>
    </li>
  );
}
