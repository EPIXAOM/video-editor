import { ChartSpline, Minus, MoveHorizontal, Play, Plus, Save, Trash2 } from "lucide-react";
import { type KeyboardEvent, type PointerEvent, type ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Button } from "../components/Button";
import { useEffectCatalog } from "../editor/EffectsPanel";
import { InterpolationSelect, ParamRow, roundTo } from "../editor/ParamRow";
import type { Clip } from "../generated/Clip";
import type { FrameRate } from "../generated/FrameRate";
import type { Interpolation } from "../generated/Interpolation";
import type { Project } from "../generated/Project";
import { INTERPOLATIONS, animated, frameInClip } from "../keyframes";
import { startGesture } from "../services/gesture";
import { actions, useApp } from "../stores/app";
import { player, usePlayer } from "../stores/player";
import { presets } from "../stores/presets";
import { allClips, clipName, formatTimecode, linkedIds, rulerStep, snap } from "../timeline/geometry";
import { lanesOf } from "./clipLanes";
import { type Lane, clampMove, graphOf, keyId, keysIn, refsOf, savableParts } from "./lanes";

/** ความกว้างของชื่อและค่าทางซ้าย และที่ว่างให้ Keyframe ที่ขอบคลิปไม่ถูกตัด */
const LABELS = 330;
const PAD = 14;
const SNAP = 6;
const DRAG = 3;
const MAX_PER_FRAME = 40;
const GRAPH = 128;

const selectClip = (project: Project, id: string) =>
  useApp.setState({ clips: new Set(linkedIds(project, id)), selection: new Set(), anchor: null });

/** คลิปภาพที่เห็น ณ Playhead ตัวบนสุดก่อน */
function clipAt(project: Project, frame: number): Clip | undefined {
  const tracks = project.tracks.filter((t) => t.kind === "visual" && !t.hidden).toReversed();
  return tracks.flatMap((t) => t.clips).find((c) => frame >= c.start && frame < c.start + c.duration);
}

/** Keyframe ทุกตัวของคลิปภาพที่เลือก จัดจังหวะและเก็บเป็น Effect ไว้ใช้กับคลิปอื่น */
export function KeyframePanel({ project }: { project: Project }) {
  const chosen = useApp((s) => s.clips);
  const visual = useMemo(() => allClips(project, "visual"), [project]);
  const clip = visual.find((c) => chosen.has(c.id));
  // เข้ามาโดยยังไม่ได้เลือกคลิป ใช้คลิปที่เห็นบนจอ
  useEffect(() => {
    const here = clip ? undefined : clipAt(project, usePlayer.getState().frame);
    if (here) selectClip(project, here.id);
    // ตรวจครั้งเดียวตอนเปิดหน้า ผู้ใช้ยกเลิกการเลือกเองได้
  }, []);
  const picker = (
    <select
      aria-label="คลิปที่กำลังทำ" value={clip?.id ?? ""} className="h-8 w-56 min-w-0 rounded-md bg-raised px-2"
      onChange={(e) => {
        const next = visual.find((c) => c.id === e.target.value);
        if (!next) return;
        selectClip(project, next.id);
        player.seek(frameInClip(next, usePlayer.getState().frame));
      }}
    >
      {!clip && <option value="">เลือกคลิป</option>}
      {visual.map((c) => (
        <option key={c.id} value={c.id}>{`${formatTimecode(c.start, project.settings.frameRate)}  ${clipName(project, c)}`}</option>
      ))}
    </select>
  );
  if (!clip) {
    return (
      <section aria-label="Keyframe" className="flex h-full flex-col bg-base-bg text-sm">
        <div className="flex items-center gap-2 border-b border-line bg-panel px-2 py-1">{picker}</div>
        <p className="m-auto max-w-md p-4 text-center text-muted">
          {visual.length === 0
            ? "ยังไม่มีคลิปภาพใน Timeline วางคลิปหรือข้อความก่อน แล้วกลับมาทำ Effect ที่นี่"
            : "เลือกคลิปที่จะทำ Effect จากรายการด้านบน หรือคลิกคลิปในแท็บ Timeline"}
        </p>
      </section>
    );
  }
  return <Editor key={clip.id} clip={clip} picker={picker} rate={project.settings.frameRate} name={clipName(project, clip)} />;
}

function Editor({ clip, picker, rate, name }: { clip: Clip; picker: ReactNode; rate: FrameRate; name: string }) {
  const catalog = useEffectCatalog();
  const groups = useMemo(() => (catalog ? lanesOf(clip, catalog) : []), [clip, catalog]);
  const all = groups.flatMap((g) => g.lanes);
  const playhead = usePlayer((s) => s.frame);
  const at = frameInClip(clip, playhead);
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [onlyMoving, setOnlyMoving] = useState(false);
  const [graphs, setGraphs] = useState<ReadonlySet<string>>(new Set());
  const [drag, setDrag] = useState<{ by: number } | null>(null);
  const [box, setBox] = useState<{ x0: number; y0: number; x1: number; y1: number } | null>(null);
  const root = useRef<HTMLElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(600);
  const [zoom, setZoom] = useState(1);
  const last = clip.duration - 1;

  useLayoutEffect(() => {
    const element = scroller.current;
    if (!element) return;
    const watch = new ResizeObserver(() => setWidth(element.clientWidth - LABELS));
    watch.observe(element);
    return () => watch.disconnect();
  }, []);

  const fit = Math.max(1, width - 2 * PAD) / Math.max(1, last);
  const maxZoom = Math.max(1, MAX_PER_FRAME / fit);
  const scale = fit * Math.min(zoom, maxZoom);
  const lane = Math.max(width, 2 * PAD + last * scale);
  const x = (frame: number) => PAD + frame * scale;
  const zoomBy = (factor: number) => {
    const next = Math.min(maxZoom, Math.max(1, Math.min(zoom, maxZoom) * factor));
    const element = scroller.current;
    const frame = at - clip.start;
    const offset = element ? x(frame) - element.scrollLeft : 0;
    setZoom(next);
    // รอให้ความกว้างใหม่ถูกวาดก่อน Playhead จึงอยู่ที่เดิมบนจอ
    requestAnimationFrame(() => {
      if (element) element.scrollLeft = PAD + frame * fit * next - Math.min(Math.max(0, offset), width);
    });
  };

  const refs = refsOf(all, clip.duration, chosen);
  const frames = refs.map((r) => r.frame);
  const focus = () => root.current?.focus({ preventScroll: true });

  const commitMove = async (keys: typeof refs, wanted: number) => {
    const by = clampMove(keys.map((k) => k.frame), wanted, clip.duration);
    if (by === 0) return;
    const ids = all.flatMap((l) => keys.filter((k) => k.target === l.target).map((k) => keyId(l.id, k.frame + by)));
    await actions.editTimeline({ type: "moveKeyframes", clip: clip.id, keys, by });
    setChosen(new Set(ids));
  };
  const removeChosen = () => {
    if (refs.length > 0) void actions.editTimeline({ type: "removeKeyframes", clip: clip.id, keys: refs });
    setChosen(new Set());
    focus();
  };
  const ease = (interpolation: Interpolation) => {
    void actions.editTimeline({ type: "easeKeyframes", clip: clip.id, keys: refs, interpolation });
    focus();
  };

  /** กด Keyframe: เลือก แล้วลากย้ายทุกตัวที่เลือกพร้อมกัน */
  const grab = (e: PointerEvent<HTMLElement>, ids: string[]) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    focus();
    const add = e.ctrlKey || e.shiftKey;
    const had = ids.every((id) => chosen.has(id));
    let next = had ? new Set(chosen) : new Set([...(add ? chosen : []), ...ids]);
    if (add && had) next = new Set([...chosen].filter((id) => !ids.includes(id)));
    setChosen(next);
    if (add && had) return;
    const keys = refsOf(all, clip.duration, next);
    const start = Number(e.currentTarget.dataset.frame);
    const still = new Set(keys.map((k) => k.frame));
    const points = [0, last, playhead - clip.start, ...all.flatMap((l) => keysIn(l.binding.param, clip.duration).map((k) => k.frame)).filter((f) => !still.has(f))];
    const element = e.currentTarget;
    element.setPointerCapture(e.pointerId);
    const from = e.clientX;
    let by = 0;
    let moved = false;
    const move = (m: globalThis.PointerEvent) => {
      moved ||= Math.abs(m.clientX - from) >= DRAG;
      if (!moved) return;
      const raw = Math.round((m.clientX - from) / scale);
      const snapped = m.altKey ? raw : snap(start + raw, [0], points, SNAP / scale).frame - start;
      by = clampMove(keys.map((k) => k.frame), snapped, clip.duration);
      setDrag({ by });
    };
    const end = (u: globalThis.PointerEvent) => {
      element.removeEventListener("pointermove", move);
      element.removeEventListener("pointerup", end);
      element.removeEventListener("pointercancel", end);
      if (u.type === "pointerup" && moved) void commitMove(keys, by).finally(() => setDrag(null));
      else {
        setDrag(null);
        // คลิกตัวเดียวในกลุ่มที่เลือกไว้ คือเลือกเหลือตัวนั้น
        if (!moved && had && !add) setChosen(new Set(ids));
      }
    };
    element.addEventListener("pointermove", move);
    element.addEventListener("pointerup", end);
    element.addEventListener("pointercancel", end);
  };

  /** ลากที่ว่างเพื่อเลือกหลายตัว */
  const marquee = {
    onPointerDown: (e: PointerEvent<HTMLElement>) => {
      if (e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      setBox({ x0: e.clientX, y0: e.clientY, x1: e.clientX, y1: e.clientY });
      if (!e.ctrlKey && !e.shiftKey) setChosen(new Set());
    },
    onPointerMove: (e: PointerEvent<HTMLElement>) => {
      if (!box) return;
      const next = { ...box, x1: e.clientX, y1: e.clientY };
      setBox(next);
      const [left, right] = [Math.min(next.x0, next.x1), Math.max(next.x0, next.x1)];
      const [top, bottom] = [Math.min(next.y0, next.y1), Math.max(next.y0, next.y1)];
      if (right - left < DRAG && bottom - top < DRAG) return;
      const touched = [...(scroller.current?.querySelectorAll<HTMLElement>("[data-key]") ?? [])].filter((k) => {
        const r = k.getBoundingClientRect();
        return r.left < right && left < r.right && r.top < bottom && top < r.bottom;
      });
      setChosen(new Set([...(e.ctrlKey || e.shiftKey ? chosen : []), ...touched.map((k) => k.dataset.key ?? "")]));
    },
    onPointerUp: () => setBox(null),
    onPointerCancel: () => setBox(null),
  };

  const keyDown = (e: KeyboardEvent) => {
    // Delete ในแผงนี้ลบ Keyframe เท่านั้น ไม่ลบทั้งคลิป
    if (e.key === "Delete" || e.key === "Backspace") {
      e.preventDefault();
      removeChosen();
    }
  };

  const scrub = (e: PointerEvent<HTMLElement>) => {
    if (e.type === "pointerdown") {
      if (e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      if (usePlayer.getState().playing) player.pause();
    } else if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
    const frame = Math.round((e.clientX - e.currentTarget.getBoundingClientRect().left - PAD) / scale);
    player.seek(clip.start + Math.min(last, Math.max(0, frame)));
  };

  const shown = groups.map((g) => ({ ...g, lanes: onlyMoving ? g.lanes.filter((l) => animated(l.binding.param)) : g.lanes })).filter((g) => g.lanes.length > 0);
  const summary = [...new Set(all.flatMap((l) => keysIn(l.binding.param, clip.duration).map((k) => k.frame)))].sort((a, b) => a - b);
  const idsAt = (frame: number) => all.filter((l) => keysIn(l.binding.param, clip.duration).some((k) => k.frame === frame)).map((l) => keyId(l.id, frame));
  const moved = (frame: number, on: boolean) => x(frame + (on && drag ? drag.by : 0));
  const parts = savableParts(clip);
  const savable = parts.effects > 0 || parts.motion.length > 0;
  const eases = new Set(refs.map((r) => {
    const param = all.find((l) => l.target === r.target)?.binding.param;
    return JSON.stringify(param?.keyframes?.find((k) => k.frame === r.frame)?.interpolation);
  }));
  const [only] = eases;
  const current = eases.size === 1 && only ? (JSON.parse(only) as Interpolation) : null;
  const marks: number[] = [];
  const step = rulerStep(scale, rate);
  for (let f = 0; f <= last; f += step) marks.push(f);

  return (
    <section ref={root} tabIndex={-1} aria-label="Keyframe" className="flex h-full flex-col bg-base-bg text-sm outline-none" onKeyDown={keyDown}>
      <div role="toolbar" aria-label="เครื่องมือ Keyframe" className="flex items-center gap-2 border-b border-line bg-panel px-2 py-1">
        {picker}
        <Button
          variant="quiet" className="px-2" title="เล่นตั้งแต่ต้นคลิปนี้"
          onClick={() => {
            player.pause();
            player.seek(clip.start);
            player.play();
          }}
        >
          <Play size={16} aria-hidden /> ดูตัวอย่าง
        </Button>
        <span className="h-5 w-px bg-line" />
        <InterpolationSelect
          value={current} mixed={eases.size > 1} disabled={refs.length === 0} label="จังหวะของ Keyframe ที่เลือก"
          onChange={ease}
        />
        <Button variant="quiet" className="w-9 px-0" disabled={refs.length === 0} aria-label="ลบ Keyframe ที่เลือก" title="ลบ Keyframe ที่เลือก (Delete)" onClick={removeChosen}>
          <Trash2 size={18} aria-hidden />
        </Button>
        <label className="flex items-center gap-2 text-xs text-muted">
          <input type="checkbox" className="size-4 accent-accent" checked={onlyMoving} onChange={(e) => setOnlyMoving(e.target.checked)} />
          เฉพาะค่าที่เคลื่อนไหว
        </label>
        <span className="flex-1" />
        <Button variant="quiet" className="w-9 px-0" aria-label="ย่อเวลา" title="ย่อเวลา" disabled={zoom <= 1} onClick={() => zoomBy(1 / 1.5)}><Minus size={18} aria-hidden /></Button>
        <Button variant="quiet" className="w-9 px-0" aria-label="ขยายเวลา" title="ขยายเวลา" disabled={zoom >= maxZoom} onClick={() => zoomBy(1.5)}><Plus size={18} aria-hidden /></Button>
        <Button variant="quiet" className="w-9 px-0" aria-label="ให้เห็นทั้งคลิป" title="ให้เห็นทั้งคลิป" onClick={() => setZoom(1)}><MoveHorizontal size={18} aria-hidden /></Button>
        <Button
          disabled={!savable} title={savable ? "เก็บไว้ใช้กับคลิปอื่นและโปรเจกต์อื่น" : "ใส่ Effect หรือเพิ่ม Keyframe ให้ค่าภาพก่อน"}
          onClick={() => presets.ask({ type: "save", clip: clip.id, name: "Effect ของฉัน" })}
        >
          <Save size={16} aria-hidden /> บันทึกเป็น Effect
        </Button>
      </div>
      <div ref={scroller} data-testid="keyframes" className="relative min-h-0 flex-1 overflow-auto">
        <div className="relative min-h-full" style={{ width: LABELS + lane }}>
          <div className="sticky top-0 z-30 flex border-b border-line bg-panel">
            <Label className="flex items-center truncate bg-panel px-3 text-xs text-muted" >{name}</Label>
            <div
              data-testid="keyframe-ruler" className="relative h-7 flex-1 cursor-ew-resize overflow-hidden text-[11px] text-muted tabular-nums select-none"
              onPointerDown={scrub} onPointerMove={scrub}
            >
              {marks.map((f) => (
                <span key={f} className="pointer-events-none absolute inset-y-0 border-l border-line pt-1 pl-1" style={{ left: x(f) }}>{formatTimecode(f, rate)}</span>
              ))}
            </div>
          </div>
          <div className="flex border-b border-line">
            <Label className="flex items-center bg-base-bg px-3 text-muted">ทุกค่า</Label>
            <div className="relative h-8 flex-1" {...marquee}>
              <span className="pointer-events-none absolute inset-y-1.5 rounded bg-clip-visual/60" style={{ left: x(0) - 6, width: last * scale + 12 }} />
              {summary.map((frame) => {
                const ids = idsAt(frame);
                const on = ids.every((id) => chosen.has(id));
                return <Key key={frame} frame={frame} left={moved(frame, on)} chosen={on} label={`Keyframe ทุกค่าที่เฟรม ${frame}`} rate={rate} onPointerDown={(e) => grab(e, ids)} onSeek={() => player.seek(clip.start + frame)} />;
              })}
            </div>
          </div>
          {shown.map((group) => (
            <div key={group.id} role="group" aria-label={`Keyframe ของ${group.title}`}>
              <div className="flex">
                <Label className="truncate bg-base-bg px-3 pt-2 pb-0.5 text-xs font-semibold">{group.title}</Label>
                <div className="flex-1" {...marquee} />
              </div>
              {group.lanes.map((l) => {
                const { param, name: full } = l.binding;
                const keys = keysIn(param, clip.duration);
                const open = graphs.has(l.id) && animated(param);
                const [first, end] = [keys[0], keys.at(-1)];
                return (
                  <div key={l.id} data-lane={l.id} className="flex border-b border-line/50">
                    <Label className="bg-base-bg pl-3">
                      <div className="flex items-start gap-1 pr-1">
                        <button
                          type="button" aria-pressed={open} disabled={!animated(param)} aria-label={`กราฟของ${full}`} title={animated(param) ? "แสดงกราฟของค่านี้" : "เพิ่ม Keyframe ก่อนจึงมีกราฟ"}
                          className={`mt-1 grid size-6 shrink-0 place-items-center rounded hover:bg-raised disabled:opacity-25 ${open ? "text-accent" : "text-muted"}`}
                          onClick={() => setGraphs(new Set(open ? [...graphs].filter((g) => g !== l.id) : [...graphs, l.id]))}
                        >
                          <ChartSpline size={14} aria-hidden />
                        </button>
                        <div className="min-w-0 flex-1"><ParamRow binding={l.binding} clip={clip} at={at} /></div>
                      </div>
                    </Label>
                    <div className="relative flex-1" style={{ height: open ? GRAPH : 32 }} {...marquee}>
                      {open ? (
                        <Graph lane={l} clip={clip} x={x} width={lane} chosen={chosen} onChoose={(id) => {
                          focus();
                          setChosen(new Set([id]));
                        }} />
                      ) : (
                        <>
                          {first && end && <span className="pointer-events-none absolute top-1/2 h-px bg-accent/40" style={{ left: x(first.frame), width: (end.frame - first.frame) * scale }} />}
                          {keys.map((k) => {
                            const id = keyId(l.id, k.frame);
                            const on = chosen.has(id);
                            return (
                              <Key
                                key={k.frame} id={id} frame={k.frame} left={moved(k.frame, on)} chosen={on} shape={k.interpolation.type} rate={rate}
                                label={`Keyframe ของ${full}ที่เฟรม ${k.frame}`} value={`${roundTo(l.binding.digits, k.value)} ${l.binding.unit}`}
                                onPointerDown={(e) => grab(e, [id])} onSeek={() => player.seek(clip.start + k.frame)}
                              />
                            );
                          })}
                        </>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          ))}
          {summary.length === 0 && (
            <p className="sticky left-0 max-w-xl px-3 py-3 text-xs text-muted">
              เริ่มทำการเคลื่อนไหว: เลื่อน Playhead ไปจุดเริ่ม กด ◇ ที่ค่าที่ต้องการ แล้วเลื่อนไปจุดจบและเปลี่ยนค่า โปรแกรมจะเพิ่ม Keyframe ให้เอง
            </p>
          )}
          {at === playhead && (
            <div data-testid="keyframe-playhead" className="pointer-events-none absolute inset-y-0 z-20 w-px bg-accent" style={{ left: LABELS + x(at - clip.start) }} />
          )}
        </div>
      </div>
      {box && Math.hypot(box.x1 - box.x0, box.y1 - box.y0) >= DRAG && (
        <div className="pointer-events-none fixed z-40 border border-accent bg-accent/10" style={{ left: Math.min(box.x0, box.x1), top: Math.min(box.y0, box.y1), width: Math.abs(box.x1 - box.x0), height: Math.abs(box.y1 - box.y0) }} />
      )}
      <p className="border-t border-line bg-panel px-3 py-1 text-xs text-muted">
        {refs.length === 0
          ? "ลาก ◆ เพื่อย้าย ลากที่ว่างเพื่อเลือกหลายตัว ดับเบิลคลิกเพื่อไปที่เฟรมนั้น"
          : `เลือก ${refs.length} Keyframe · เฟรม ${Math.min(...frames) + (drag?.by ?? 0)}${frames.length > 1 ? `–${Math.max(...frames) + (drag?.by ?? 0)}` : ""} ของคลิป · กด Delete เพื่อลบ`}
      </p>
    </section>
  );
}

function Label({ className, children }: { className: string; children: ReactNode }) {
  return <div className={`sticky left-0 z-20 shrink-0 border-r border-line ${className}`} style={{ width: LABELS }}>{children}</div>;
}

/** สี่เหลี่ยมคือค้างค่า วงกลมคือค่อย ๆ เปลี่ยน ขนมเปียกปูนคือคงที่ */
function Key({ id, frame, left, chosen, shape = "linear", label, value, rate, onPointerDown, onSeek }: {
  id?: string; frame: number; left: number; chosen: boolean; shape?: Interpolation["type"]; label: string; value?: string; rate: FrameRate;
  onPointerDown: (e: PointerEvent<HTMLElement>) => void; onSeek: () => void;
}) {
  const form = shape === "hold" ? "rounded-none" : shape === "linear" ? "rotate-45 rounded-[1px]" : "rounded-full";
  const how = INTERPOLATIONS.find((i) => i.type === shape)?.label;
  return (
    <button
      type="button" data-key={id} data-frame={frame} aria-label={label} aria-pressed={chosen} tabIndex={-1}
      title={[formatTimecode(frame, rate), value, id && how].filter(Boolean).join(" · ")}
      className="absolute top-1/2 z-10 grid size-5 -translate-x-1/2 -translate-y-1/2 cursor-pointer place-items-center" style={{ left }}
      onPointerDown={onPointerDown} onDoubleClick={onSeek}
    >
      <span className={`size-2.5 ${form} ${chosen ? "bg-ink outline-2 outline-accent" : "bg-accent"}`} />
    </button>
  );
}

/** กราฟของค่าตามเวลา ลากจุดขึ้นลงเพื่อเปลี่ยนค่า */
function Graph({ lane, clip, x, width, chosen, onChoose }: {
  lane: Lane; clip: Clip; x: (frame: number) => number; width: number; chosen: ReadonlySet<string>; onChoose: (id: string) => void;
}) {
  const { binding: b } = lane;
  // ระหว่างลาก ช่วงค่าไม่หดตาม แต่ขยายเมื่อลากเกิน จุดจึงไม่หลุดจากกรอบ
  const [held, setHeld] = useState<{ low: number; high: number } | null>(null);
  const graph = graphOf(b.param, clip.duration);
  const low = Math.min(graph.low, held?.low ?? graph.low);
  const high = Math.max(graph.high, held?.high ?? graph.high);
  const y = (value: number) => GRAPH - 8 - ((value - low) / (high - low)) * (GRAPH - 16);
  const line = graph.points.map((p, i) => `${i === 0 ? "M" : "L"}${x(p.frame).toFixed(1)} ${y(p.value).toFixed(1)}`).join("");
  const down = (e: PointerEvent<SVGElement>, frame: number, value: number) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    onChoose(keyId(lane.id, frame));
    const element = e.currentTarget;
    element.setPointerCapture(e.pointerId);
    const from = e.clientY;
    const gesture = startGesture();
    setHeld({ low, high });
    const move = (m: globalThis.PointerEvent) => {
      if (Math.abs(m.clientY - from) < 1) return;
      const next = value - ((m.clientY - from) / (GRAPH - 16)) * (high - low);
      gesture.send(b.set(roundTo(b.digits, Math.min(b.max, Math.max(b.min, next))), clip.start + frame));
    };
    const end = () => {
      element.removeEventListener("pointermove", move);
      element.removeEventListener("pointerup", end);
      element.removeEventListener("pointercancel", end);
      void gesture.end().then(() => setHeld(null));
    };
    element.addEventListener("pointermove", move);
    element.addEventListener("pointerup", end);
    element.addEventListener("pointercancel", end);
  };
  const svg = useRef<SVGSVGElement>(null);
  useEffect(() => void svg.current?.parentElement?.scrollIntoView({ block: "nearest", inline: "nearest" }), []);
  return (
    <svg ref={svg} width={width} height={GRAPH} className="absolute inset-0 overflow-hidden" role="img" aria-label={`กราฟ${b.name}`}>
      {[high, low].map((v, i) => (
        <text key={i} x={4} y={i === 0 ? 12 : GRAPH - 4} className="pointer-events-none fill-muted text-[10px]">{`${roundTo(b.digits, v)} ${b.unit}`}</text>
      ))}
      <path d={line} fill="none" className="pointer-events-none stroke-accent" strokeWidth={1.5} />
      {keysIn(b.param, clip.duration).map((k) => {
        const id = keyId(lane.id, k.frame);
        return (
          <circle
            key={k.frame} cx={x(k.frame)} cy={y(k.value)} r={5} data-graph-key={k.frame} strokeWidth={2}
            className={`cursor-ns-resize stroke-accent ${chosen.has(id) ? "fill-ink" : "fill-base-bg"}`}
            onPointerDown={(e) => down(e, k.frame, k.value)}
          >
            <title>{`${roundTo(b.digits, k.value)} ${b.unit}`}</title>
          </circle>
        );
      })}
    </svg>
  );
}
