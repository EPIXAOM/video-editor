import { useEffect, useState } from "react";
import type { AudioFilter } from "../generated/AudioFilter";
import type { FilterKind } from "../generated/FilterKind";
import type { FilterSpec } from "../generated/FilterSpec";
import type { ParamSpec } from "../generated/ParamSpec";
import type { TimelineCommand } from "../generated/TimelineCommand";
import { KeyButton, ParamRow, digitsOf } from "../editor/ParamRow";
import { useEdit } from "../editor/edit";
import { useApp } from "../stores/app";
import { allClips } from "../timeline/geometry";
import { ClipSoundPanel } from "./ClipSoundPanel";
import { ResponseGraph } from "./ResponseGraph";
import { audio, useAudio, useBus } from "./store";

/** ค่าของ Filter ไม่มี Keyframe จึงไม่ขึ้นกับเวลา */
const ALWAYS = { start: 0, duration: 1 };

/** Filter ของช่องที่เลือกใน Mixer ทำงานจากบนลงล่าง */
export function FilterPanel() {
  const bus = useBus();
  const catalog = useAudio((s) => s.catalog);
  const project = useApp((s) => s.view?.project);
  const clips = useApp((s) => s.clips);
  useEffect(() => void audio.load(), []);
  if (!bus || !catalog || !project) return null;
  const sounds = allClips(project, "audio").filter((c) => clips.has(c.id));
  return (
    <aside aria-label="Filter เสียง" className="h-full overflow-auto bg-panel p-3 text-sm">
      <div className="flex items-center justify-between gap-2">
        <h2 className="min-w-0 truncate font-semibold">Filter ของ {bus.name}</h2>
        <AddFilter track={bus.id} disabled={bus.locked} />
      </div>
      {bus.locked && <p role="note" className="mt-2 text-xs text-accent">track นี้ล็อกอยู่ ปลดล็อกที่รูปกุญแจใน Timeline ก่อนปรับเสียง</p>}
      <fieldset disabled={bus.locked} className="min-w-0 disabled:opacity-60">
        <FilterChain track={bus.id} filters={bus.filters} sampleRate={project.settings.sampleRate} savable />
      </fieldset>
      {sounds.length > 0 && <ClipSoundPanel clips={sounds} project={project} />}
    </aside>
  );
}

function AddFilter({ track, disabled }: { track: string | null; disabled: boolean }) {
  const catalog = useAudio((s) => s.catalog);
  const edit = useEdit();
  return (
      <select
        aria-label="เพิ่ม Filter" value="" title="เพิ่ม Filter ไว้ท้ายรายการ" disabled={disabled}
        className="h-7 min-w-0 shrink-0 rounded-md bg-raised px-2 text-xs disabled:opacity-40"
        onChange={(e) => {
          if (e.target.value) void edit({ type: "addFilter", track, kind: e.target.value as FilterKind });
        }}
      >
        <option value="">+ เพิ่ม Filter</option>
        {catalog?.filters.map((f) => <option key={f.kind} value={f.kind} title={f.description}>{f.label}</option>)}
      </select>
  );
}

/** Preset และรายการ Filter ใช้ทั้งกับ track, Master และ Filter ที่ตั้งไว้ล่วงหน้าของเสียงพากย์ */
export function FilterChain({ track, filters, sampleRate, savable = false }: {
  track: string | null; filters: AudioFilter[]; sampleRate: number;
  /** จัดการ Preset ของฉันจากตรงนี้ได้ */
  savable?: boolean;
}) {
  const catalog = useAudio((s) => s.catalog);
  useEffect(() => {
    if (!useAudio.getState().catalog) void audio.load();
  }, []);
  if (!catalog) return null;
  return (
    <>
      <ChainPresets track={track} filters={filters} savable={savable} />
      {!savable && <div className="mt-3 flex justify-end"><AddFilter track={track} disabled={false} /></div>}
      {filters.length === 0 ? (
        <p className="mt-3 text-xs text-muted">ยังไม่มี Filter เลือกชุดสำเร็จรูปด้านบน หรือเพิ่มทีละตัวจาก “เพิ่ม Filter”</p>
      ) : (
        <>
          <p className="mt-3 text-xs text-muted">ทำงานจากบนลงล่าง สลับลำดับแล้วเสียงเปลี่ยนได้</p>
          <ol className="mt-2 grid grid-cols-1 gap-2">
            {filters.map((filter, index) => {
              const spec = catalog.filters.find((f) => f.kind === filter.kind);
              return spec && (
                <FilterCard
                  key={filter.id} track={track} filter={filter} spec={spec} index={index} count={filters.length}
                  sampleRate={sampleRate}
                />
              );
            })}
          </ol>
        </>
      )}
    </>
  );
}

function ChainPresets({ track, filters, savable }: { track: string | null; filters: AudioFilter[]; savable: boolean }) {
  const edit = useEdit();
  const apply = (chosen: AudioFilter[]) => void edit({ type: "applyFilters", track, filters: chosen, replace });
  const catalog = useAudio((s) => s.catalog);
  const mine = useAudio((s) => s.presets) ?? [];
  const replace = useAudio((s) => s.replace);
  const row = "flex h-7 min-w-0 flex-1 items-center truncate rounded-md bg-raised px-2 text-left text-xs hover:text-accent";
  return (
    <section aria-label="Preset เสียง" className="mt-3 border-t border-line pt-2">
      <div className="flex items-center justify-between gap-2">
        <h3 className="text-xs text-muted">Preset สำเร็จรูป</h3>
        <label className="flex items-center gap-1 text-xs text-muted" title="ถ้าไม่เลือก Preset จะต่อท้าย Filter ที่มีอยู่">
          <input type="checkbox" checked={replace} className="accent-accent" onChange={(e) => audio.setReplace(e.target.checked)} />
          แทน Filter เดิม
        </label>
      </div>
      <div className="mt-1 grid grid-cols-2 gap-1">
        {catalog?.presets.map((p) => (
          <button key={p.label} type="button" title={p.description} className={row} onClick={() => apply(p.filters)}>{p.label}</button>
        ))}
      </div>
      {mine.length > 0 && <h3 className="mt-2 text-xs text-muted">Preset ของฉัน</h3>}
      <ul className="mt-1 grid gap-1">
        {mine.map((p) => (
          <li key={p.id} className="flex items-center gap-1">
            <button type="button" title={`ใช้ “${p.name}” (${p.filters.length} Filter)`} className={row} onClick={() => apply(p.filters)}>{p.name}</button>
            {savable && <KeyButton label={`เปลี่ยนชื่อ Preset ${p.name}`} disabled={false} onClick={() => audio.askRename(p)}>✎</KeyButton>}
            {savable && <KeyButton label={`ลบ Preset ${p.name}`} disabled={false} onClick={() => audio.askDelete(p)}>✕</KeyButton>}
          </li>
        ))}
      </ul>
      {savable && filters.length > 0 && (
        <button type="button" className="mt-1 h-7 w-full rounded-md bg-raised text-xs hover:text-accent" onClick={() => audio.askSave(track)}>
          บันทึกเป็น Preset
        </button>
      )}
    </section>
  );
}

const valueOf = (filter: AudioFilter, spec: ParamSpec) => filter.params[spec.key] ?? spec.default;
const GRAPHS: FilterKind[] = ["equalizer", "highPass", "lowPass"];

function FilterCard({ track, filter, spec, index, count, sampleRate }: {
  track: string | null; filter: AudioFilter; spec: FilterSpec; index: number; count: number; sampleRate: number;
}) {
  const send = useEdit();
  const edit = (command: TimelineCommand) => void send(command);
  const [open, setOpen] = useState(true);
  const target = { track, filter: filter.id };
  const name = spec.label;
  const set = (values: [string, number][], reset = false): TimelineCommand => ({ type: "setFilterParams", ...target, values, reset });
  const changed = spec.params.some((p) => valueOf(filter, p) !== p.default);
  const graph = GRAPHS.includes(filter.kind);
  return (
    <li
      aria-label={`Filter ${name}`}
      className={`min-w-0 rounded-md border border-line bg-panel/60 px-1.5 py-1.5 ${filter.enabled ? "" : "opacity-60"}`}
    >
      <div className="flex items-center gap-1">
        <input
          type="checkbox" checked={filter.enabled} aria-label={`เปิดใช้${name}`} title={filter.enabled ? "ปิด Filter นี้ชั่วคราว" : "เปิด Filter นี้"}
          className="size-4 shrink-0 accent-accent"
          onChange={(e) => edit({ type: "setFilterEnabled", ...target, enabled: e.target.checked })}
        />
        <button
          type="button" aria-expanded={open} title={spec.description} className="min-w-0 flex-1 truncate text-left font-medium"
          onClick={() => setOpen(!open)}
        >
          {open ? "▾" : "▸"} {name}
        </button>
        <KeyButton label={`ย้าย${name}ขึ้น`} disabled={index === 0} onClick={() => edit({ type: "moveFilter", ...target, to: index - 1 })}>↑</KeyButton>
        <KeyButton label={`ย้าย${name}ลง`} disabled={index === count - 1} onClick={() => edit({ type: "moveFilter", ...target, to: index + 1 })}>↓</KeyButton>
        <KeyButton label={`คืนค่าเริ่มต้นทั้งหมดของ${name}`} disabled={!changed} onClick={() => edit(set([], true))}>↺</KeyButton>
        <KeyButton label={`ลบ${name}`} disabled={false} onClick={() => edit({ type: "removeFilter", ...target })}>✕</KeyButton>
      </div>
      {open && (
        <div className="mt-1">
          <p className="text-xs text-muted">{spec.description}</p>
          <select
            aria-label={`ค่าสำเร็จรูปของ${name}`} value="" className="my-1 h-7 w-full rounded-md bg-raised px-1.5 text-xs"
            onChange={(e) => {
              const preset = spec.presets[Number(e.target.value)];
              if (preset) edit(set(preset.values, true));
            }}
          >
            <option value="">เลือกค่าสำเร็จรูป…</option>
            {spec.presets.map((p, i) => <option key={p.label} value={i}>{p.label}</option>)}
          </select>
          {graph && <ResponseGraph filter={filter} sampleRate={sampleRate} command={set} />}
          {spec.params.map((p) => {
            const label = `${p.label}ของ${name}`;
            if (p.choices.length > 0) {
              return (
                <label key={p.key} className="flex items-center gap-1 py-0.5">
                  <span className="min-w-0 flex-1 truncate text-muted">{p.label}</span>
                  <select
                    aria-label={label} value={Math.round(valueOf(filter, p))} className="h-7 min-w-0 max-w-[9rem] rounded-md bg-raised px-1.5"
                    onChange={(e) => edit(set([[p.key, Number(e.target.value)]]))}
                  >
                    {p.choices.map((c, i) => <option key={c} value={i}>{c}</option>)}
                  </select>
                </label>
              );
            }
            return (
              <ParamRow
                key={p.key} clip={ALWAYS} at={0} slider={!graph} wide
                binding={{
                  key: p.key, label: p.label, name: label, unit: p.unit, min: p.min, max: p.max, drag: p.step, digits: digitsOf(p.step),
                  initial: p.default, param: { value: valueOf(filter, p) },
                  set: (v) => set([[p.key, v]]), reset: () => set([[p.key, p.default]]),
                }}
              />
            );
          })}
        </div>
      )}
    </li>
  );
}
