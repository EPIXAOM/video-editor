import type { Clip } from "../generated/Clip";
import type { Edge } from "../generated/Edge";
import type { ParamSpec } from "../generated/ParamSpec";
import type { Project } from "../generated/Project";
import type { Transition } from "../generated/Transition";
import type { TransitionKind } from "../generated/TransitionKind";
import type { TransitionView } from "../generated/TransitionView";
import { allClips } from "../timeline/geometry";
import type { EffectCatalog } from "../services/api";
import { actions, useApp } from "../stores/app";
import { player } from "../stores/player";
import { useEffectCatalog } from "./EffectsPanel";
import { KeyButton, ParamRow, digitsOf } from "./ParamRow";

/** ยาวสุดที่ Rust รับ */
const MAX_SECONDS = 60;
const EDGES: { edge: Edge; label: string; sound: string }[] = [
  { edge: "start", label: "ต้นคลิป", sound: "ต้นเสียง" }, { edge: "end", label: "ท้ายคลิป", sound: "ท้ายเสียง" },
];
/** แบบที่ใช้กับเสียงได้ ตรงกับ `TransitionKind::for_audio` */
const SOUND_LABELS: Partial<Record<TransitionKind, string>> = { crossDissolve: "Crossfade", fadeIn: "Fade In", fadeOut: "Fade Out" };

/** Transition ที่ต้นและท้ายของคลิปที่เลือก เลือกหลายคลิปแล้วใส่พร้อมกันได้ แต่ปรับค่าได้ทีละคลิป */
export function TransitionPanel({ clips, project, sound = false }: { clips: Clip[]; project: Project; sound?: boolean }) {
  const all = useEffectCatalog();
  const catalog = all && sound
    ? { ...all, transitions: all.transitions.flatMap((t) => (SOUND_LABELS[t.kind] ? [{ ...t, label: SOUND_LABELS[t.kind] as string, description: "" }] : [])) }
    : all;
  const views = useApp((s) => s.view?.transitions);
  const [clip] = clips;
  if (!clip || !catalog || !views) return null;
  return (
    <section aria-label={sound ? "Crossfade ของเสียง" : "Transition"} className="mt-4 border-t border-line pt-3">
      <h3 className="font-semibold">{sound ? "Crossfade และ Fade ของเสียง" : "Transition"}</h3>
      {clips.length > 1 && <p className="mt-1 text-xs text-muted">เลือกหลายคลิปอยู่ แบบที่เลือกจะใส่ให้ทุกคลิป</p>}
      {EDGES.map(({ edge, ...labels }) => {
        const label = sound ? labels.sound : labels.label;
        if (clips.length > 1) {
          return <KindField key={edge} label={label} edge={edge} ids={clips.map((c) => c.id)} catalog={catalog} current={null} />;
        }
        // Transition ที่คร่อมจุดตัดเก็บไว้ที่คลิปหลัง แต่แสดงที่ท้ายของคลิปหน้าด้วย
        const view = views.find((v) => (edge === "end" && v.previous === clip.id) || (v.clip === clip.id && v.edge === edge));
        const owner = view && allClips(project).find((c) => c.id === view.clip);
        const transition = view && owner?.transitions?.[view.edge];
        return (
          <div key={edge}>
            <KindField label={label} edge={edge} ids={[clip.id]} catalog={catalog} current={transition?.kind ?? null} view={view} />
            {view && owner && transition && (
              <Details
                key={view.clip + view.edge} label={label} view={view} owner={owner} transition={transition}
                catalog={catalog} sound={sound} fps={project.settings.frameRate.num / project.settings.frameRate.den}
              />
            )}
          </div>
        );
      })}
    </section>
  );
}

function KindField({ label, edge, ids, catalog, current, view }: {
  label: string; edge: Edge; ids: string[]; catalog: EffectCatalog; current: TransitionKind | null; view?: TransitionView | undefined;
}) {
  const kinds = catalog.transitions.filter((t) => t.only === null || t.only === edge);
  return (
    <label className="mt-2 flex items-center justify-between gap-2">
      <span className="text-muted">{label}</span>
      <select
        aria-label={`Transition ${label}`} value={current ?? ""} className="h-7 min-w-0 rounded-md bg-raised px-2"
        onChange={(e) => {
          const kind = e.target.value as TransitionKind | "";
          if (kind) void actions.editTimeline({ type: "setTransition", clips: ids, edge, kind });
          else if (view) void actions.editTimeline({ type: "removeTransition", clip: view.clip, edge: view.edge });
        }}
      >
        <option value="">{ids.length > 1 ? "เลือกแบบ" : "ไม่มี"}</option>
        {kinds.map((t) => <option key={t.kind} value={t.kind} title={t.description}>{t.label}</option>)}
      </select>
    </label>
  );
}

function Details({ label, view, owner, transition, catalog, fps, sound }: {
  sound: boolean; label: string; view: TransitionView; owner: Clip; transition: Transition; catalog: EffectCatalog; fps: number;
}) {
  const spec = catalog.transitions.find((t) => t.kind === transition.kind);
  if (!spec) return null;
  const target = { clip: view.clip, edge: view.edge };
  const seconds = (frames: number) => (frames / fps).toFixed(2);
  const real = view.end - view.start;
  const held = [
    view.heldAfter > 0 && `ค้างภาพสุดท้ายของคลิปหน้า ${seconds(view.heldAfter)} วินาที`,
    view.heldBefore > 0 && `ค้างภาพแรกของคลิปหลัง ${seconds(view.heldBefore)} วินาที`,
  ].filter(Boolean);
  const value = (p: ParamSpec) => transition.params[p.key] ?? p.default;
  const changed = spec.params.some((p) => value(p) !== p.default);
  const preview = () => {
    player.pause();
    player.seek(Math.max(0, view.start - Math.round(fps / 2)));
    player.play();
  };
  return (
    <div className="mt-1 rounded-md border border-line bg-panel/60 px-1.5 py-1.5">
      <div className="flex items-center gap-1">
        <button type="button" className="h-6 rounded px-1.5 text-xs hover:bg-raised" title="เล่นตั้งแต่ก่อน Transition เล็กน้อย" onClick={preview}>
          ▶ ดูตัวอย่าง
        </button>
        <span className="flex-1" />
        <KeyButton label={`คืนค่าเริ่มต้นของ Transition ${label}`} disabled={!changed} onClick={() => void actions.editTimeline({ type: "resetTransition", ...target })}>↺</KeyButton>
        <KeyButton label={`ลบ Transition ${label}`} disabled={false} onClick={() => void actions.editTimeline({ type: "removeTransition", ...target })}>✕</KeyButton>
      </div>
      <ParamRow
        clip={owner} at={owner.start}
        binding={{
          key: "duration", label: "ความยาว", name: `ความยาว Transition ${label}`, unit: "s", min: 1 / fps, max: MAX_SECONDS,
          drag: 0.02, digits: 2, initial: 1, param: { value: transition.duration / fps },
          set: (v) => ({ type: "setTransitionDuration", ...target, duration: Math.max(1, Math.round(v * fps)) }),
          reset: () => ({ type: "setTransitionDuration", ...target, duration: Math.round(fps) }),
        }}
      />
      {spec.params.map((p) =>
        p.choices.length > 0 ? (
          <label key={p.key} className="flex items-center gap-1 py-0.5">
            <span className="min-w-0 flex-1 truncate text-muted">{p.label}</span>
            <select
              aria-label={`${p.label}ของ Transition ${label}`} value={Math.round(value(p))} className="h-7 min-w-0 max-w-[9rem] rounded-md bg-raised px-1.5"
              onChange={(e) => void actions.editTimeline({ type: "setTransitionParam", ...target, key: p.key, value: Number(e.target.value) })}
            >
              {p.choices.map((c, i) => <option key={c} value={i}>{c}</option>)}
            </select>
          </label>
        ) : (
          <ParamRow
            key={p.key} clip={owner} at={owner.start}
            binding={{
              key: p.key, label: p.label, name: `${p.label}ของ Transition ${label}`, unit: p.unit, min: p.min, max: p.max,
              drag: p.step, digits: digitsOf(p.step), initial: p.default, param: { value: value(p) },
              set: (v) => ({ type: "setTransitionParam", ...target, key: p.key, value: v }),
              reset: () => ({ type: "setTransitionParam", ...target, key: p.key, value: p.default }),
            }}
          />
        ),
      )}
      {view.previous !== null && <p className="mt-1 text-xs text-muted">คร่อมจุดตัด ใช้ร่วมกับคลิปที่ติดกัน</p>}
      {real < transition.duration && (
        <p role="note" className="mt-1 text-xs text-accent">คลิปสั้นกว่าที่ตั้งไว้ ใช้ได้จริง {seconds(real)} วินาที</p>
      )}
      {held.length > 0 && sound && (
        <p role="note" className="mt-1 text-xs text-accent">
          ไฟล์มีเสียงไม่พอนอกจุดตัด บางช่วงจึงได้ยินเพียงคลิปเดียวและเสียงเบาลงตรงจุดตัด ลดความยาว หรือตัดขอบคลิปให้เหลือเสียงสำรอง
        </p>
      )}
      {held.length > 0 && !sound && (
        <p role="note" className="mt-1 text-xs text-accent">
          ไฟล์มีภาพไม่พอนอกจุดตัด จึง{held.join(" และ")} ลดความยาว หรือตัดขอบคลิปให้เหลือภาพสำรองเพื่อไม่ให้ภาพค้าง
        </p>
      )}
    </div>
  );
}
