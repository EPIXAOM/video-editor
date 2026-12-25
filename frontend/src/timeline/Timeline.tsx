import { AudioLines, Magnet, Unlink2 } from "lucide-react";
import { type MouseEvent, type PointerEvent, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Clip } from "../generated/Clip";
import type { Track } from "../generated/Track";
import { type CommandId, unlink } from "../commands";
import { Button, CommandButton } from "../components/Button";
import { ContextMenu, type MenuEntry, type MenuRequest } from "../components/ContextMenu";
import type { Project } from "../generated/Project";
import { actions, useApp } from "../stores/app";
import { player, usePlayer } from "../stores/player";
import {
  frameAtX, isOverTimeline, setScroller, timelineView, trackAt, trackHeight, useTimeline,
} from "../stores/timeline";
import { useEffectCatalog } from "../editor/EffectsPanel";
import { ClipBox } from "./ClipBox";
import { MarkerGuides, MarkerStrip } from "./Markers";
import { chosenSounds, soundName, soundsOf } from "./sounds";
import { TrackHeader } from "./TrackHeader";
import {
  allClips, clipEnd, formatTimecode, linkedIds, moveMarker, placeMarker, rulerStep, snap, snapPoints,
} from "./geometry";

const SNAP_PIXELS = 8;
const DRAG_PIXELS = 4;

type Mode = "move" | "start" | "end";
interface Drag {
  id: string;
  mode: Mode;
  group: ReadonlySet<string>;
  grabbed: number;
  startX: number;
  startY: number;
  /** track ต้นทางของคลิปที่จับ */
  from: string;
  /** track ปลายทาง เมื่อลากขึ้นลงไป track อื่นชนิดเดียวกัน */
  track: string;
  /** ระยะแนวตั้งจาก track ต้นทาง */
  dy: number;
  /** ลากทุกคลิปที่เลือกไว้ไปพร้อมกัน */
  many: boolean;
  /** ตำแหน่งเริ่มของคลิปที่จับ ใช้หาระยะที่เลื่อน */
  anchor: number;
  /** Ctrl+ลากขอบ: คลิปที่อยู่หลังเลื่อนตาม */
  ripple: boolean;
  /** ตำแหน่งใหม่ของขอบที่ลาก null เมื่อยังขยับไม่พอจะนับเป็นการลาก */
  to: number | null;
  snappedAt: number | null;
}

export function Timeline() {
  const project = useApp((s) => s.view?.project);
  if (!project) return null;
  return (
    <section aria-label="Timeline" className="flex h-full flex-col bg-base-bg">
      <Tools />
      <Tracks project={project} />
    </section>
  );
}

function Tools() {
  const snapping = useTimeline((s) => s.snapping);
  return (
    <div role="toolbar" aria-label="เครื่องมือ Timeline" className="flex items-center gap-1 border-b border-line bg-panel px-2 py-1">
      <CommandButton id="split" />
      <CommandButton id="removeClips" />
      <CommandButton id="closeGaps" />
      <CommandButton id="addText" />
      <CommandButton id="addMarker" />
      <CommandButton id="recordVoice" />
      <span className="mx-1 h-5 w-px bg-line" />
      <CommandButton id="addVisualTrack" />
      <CommandButton id="addAudioTrack" />
      <Button
        variant="quiet" aria-pressed={snapping} aria-label="ดูดติดขอบคลิป" title="ดูดติดขอบคลิป (N)"
        className={`w-9 px-0 ${snapping ? "bg-raised" : "text-muted"}`} onClick={timelineView.toggleSnapping}
      >
        <Magnet size={18} aria-hidden />
      </Button>
      <span className="flex-1" />
      <CommandButton id="zoomOut" />
      <CommandButton id="zoomIn" />
      <CommandButton id="fitTimeline" />
    </div>
  );
}

function Tracks({ project }: { project: Project }) {
  const scroller = useRef<HTMLDivElement>(null);
  const headers = useRef<HTMLDivElement>(null);
  useTimeline((s) => s.heights);
  const [view, setView] = useState({ left: 0, width: 0 });
  const scale = useTimeline((s) => s.scale);
  const mediaDrag = useTimeline((s) => s.mediaDrag);
  const chosen = useApp((s) => s.clips);
  const [drag, setDrag] = useState<Drag | null>(null);
  const [menu, setMenu] = useState<MenuRequest | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);
  const end = Math.max(0, ...allClips(project).map(clipEnd));
  // track ภาพที่อยู่หลังใน list แสดงทับ จึงวางไว้ข้างบน
  const rows = useMemo(
    () => [
      ...project.tracks.filter((t) => t.kind === "visual").reverse(),
      ...project.tracks.filter((t) => t.kind === "audio"),
    ],
    [project],
  );

  useEffect(() => {
    const element = scroller.current;
    if (!element) return;
    setScroller(element);
    const measure = () => {
      setView({ left: element.scrollLeft, width: element.clientWidth });
      if (headers.current) headers.current.scrollTop = element.scrollTop;
    };
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    element.addEventListener("scroll", measure);
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      if (e.ctrlKey) timelineView.zoomBy(Math.exp(-e.deltaY / 400), frameAtX(e.clientX));
      else if (e.shiftKey) element.scrollTop += e.deltaY;
      else element.scrollLeft += e.deltaX || e.deltaY;
    };
    element.addEventListener("wheel", wheel, { passive: false });
    return () => {
      setScroller(null);
      observer.disconnect();
      element.removeEventListener("scroll", measure);
      element.removeEventListener("wheel", wheel);
    };
  }, []);

  useEffect(() => {
    if (!drag) return;
    const cancel = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      setDrag(null);
    };
    addEventListener("keydown", cancel, true);
    return () => removeEventListener("keydown", cancel, true);
  }, [drag]);

  const begin = (e: PointerEvent<HTMLElement>, id: string, from: string) => {
    const clip = allClips(project).find((c) => c.id === id);
    if (e.button !== 0 || !clip) return;
    const mode = ((e.target as HTMLElement).dataset.edge as Mode | undefined) ?? "move";
    const linked = new Set(linkedIds(project, id));
    const selected = useApp.getState().clips;
    const many = mode === "move" && !e.ctrlKey && selected.has(id) && [...selected].some((c) => !linked.has(c));
    const group = many ? new Set(selected) : linked;
    const ripple = mode !== "move" && e.ctrlKey;
    if (!many) selectClips(group, e.ctrlKey && !ripple);
    const edge = mode === "end" ? clipEnd(clip) : clip.start;
    e.currentTarget.setPointerCapture(e.pointerId);
    const grabbed = frameAtX(e.clientX) - edge;
    setDrag({
      id, mode, group, grabbed, startX: e.clientX, startY: e.clientY, from, track: from, dy: 0, to: null, snappedAt: null,
      many, ripple, anchor: clip.start,
    });
  };

  const track = (e: PointerEvent) => {
    const clip = drag && allClips(project).find((c) => c.id === drag.id);
    if (!clip) return;
    if (drag.to === null && Math.hypot(e.clientX - drag.startX, e.clientY - drag.startY) < DRAG_PIXELS) return;
    const wanted = frameAtX(e.clientX) - drag.grabbed;
    const edges = drag.mode === "move" ? [0, clip.duration] : [0];
    const snapping = useTimeline.getState().snapping && !e.altKey;
    const points = snapPoints(project, drag.group, usePlayer.getState().frame);
    const { frame, at } = snap(wanted, edges, points, snapping ? SNAP_PIXELS / scale : -1);
    let { track: target, dy } = drag;
    if (drag.mode === "move" && !drag.many) {
      const kind = (id: string) => project.tracks.find((t) => t.id === id);
      const over = kind(trackAt(e.clientX, e.clientY) ?? "");
      if (over && !over.locked && over.kind === kind(drag.from)?.kind) {
        target = over.id;
        dy = top(over.id) - top(drag.from);
      }
    }
    setDrag({ ...drag, to: Math.max(0, frame), snappedAt: at, track: target, dy });
  };

  const drop = () => {
    setDrag(null);
    if (drag?.to == null) return;
    const { id: clip, mode, to, track, from } = drag;
    const start = allClips(project).find((c) => c.id === clip)?.start ?? to;
    if (drag.many) void actions.editTimeline({ type: "moveClips", clips: [...drag.group], by: to - start });
    else if (mode === "move") void actions.editTimeline({ type: "move", clip, to, ...(track !== from ? { track } : {}) });
    else void actions.editTimeline({ type: drag.ripple ? "rippleTrim" : "trim", clip, edge: mode, to });
  };

  const openMenu = (e: MouseEvent, id: string | null) => {
    e.preventDefault();
    e.stopPropagation();
    if (id && !chosen.has(id)) selectClips(new Set(linkedIds(project, id)), false);
    const items: (CommandId | MenuEntry)[] = id
      ? ["split", "freezeInsert", "copyClips", "cutClips", "duplicateClips", "removeClips", "rippleDelete", ...soundMenu(project, id)]
      : ["pasteClips", "pasteInsert", "selectAllClips", "closeGaps", "fitTimeline", "addVisualTrack", "addAudioTrack"];
    setMenu({ x: e.clientX, y: e.clientY, items });
  };

  let marker: number | null = null;
  if (drag?.to != null) {
    const single = drag.mode === "move" && !drag.many;
    marker = (single ? moveMarker(project, drag.id, drag.to) : null) ?? drag.snappedAt;
  } else if (mediaDrag && mediaDrag.ids.length > 0 && isOverTimeline(mediaDrag.x, mediaDrag.y)) {
    marker = placeMarker(project.tracks, frameAtX(mediaDrag.x));
  }
  const marquee = useMarquee(project);
  const headerMenu = (e: MouseEvent, track: string) => {
    e.preventDefault();
    useTimeline.setState({ menuTrack: track });
    setMenu({ x: e.clientX, y: e.clientY, items: ["renameTrack", "removeTrack", "addVisualTrack", "addAudioTrack"] });
  };
  const markerMenu = (e: MouseEvent, items: MenuEntry[]) => {
    e.preventDefault();
    e.stopPropagation();
    setMenu({ x: e.clientX, y: e.clientY, items });
  };
  const from = (view.left - 200) / scale;
  const to = (view.left + view.width + 200) / scale;

  return (
    <div className="flex min-h-0 flex-1">
      <div className="flex w-44 shrink-0 flex-col border-r border-line bg-panel text-xs">
        <div className="flex h-12 shrink-0 items-end border-b border-line px-2 pb-0.5 text-[11px] text-muted">Marker (ลากเพื่อกำหนดช่วง)</div>
        <div
          ref={headers} className="min-h-0 flex-1 overflow-hidden"
          onWheel={(e) => {
            if (scroller.current) scroller.current.scrollTop += e.deltaY;
          }}
        >
          {rows.map((t) => (
            <TrackHeader
              key={t.id} track={t} height={trackHeight(t.id, t.kind)} onContextMenu={(e) => headerMenu(e, t.id)}
            />
          ))}
          <div className="h-4" />
        </div>
      </div>
      <div ref={scroller} data-testid="timeline" className="relative min-w-0 flex-1 overflow-auto">
        <div
          className="relative min-h-full min-w-full"
          style={{ width: end * scale + view.width / 2 }}
          onContextMenu={(e) => openMenu(e, null)}
        >
          <div className="sticky top-0 z-20">
            <Ruler from={from} to={to} scale={scale} project={project} />
            <MarkerStrip project={project} scale={scale} from={from} to={to} openMenu={markerMenu} />
          </div>
          <MarkerGuides project={project} scale={scale} from={from} to={to} />
          {rows.map((t) => (
            <div
              key={t.id} aria-label={t.name} role="listbox" aria-multiselectable data-track={t.id}
              style={{ height: trackHeight(t.id, t.kind) }}
              className={`relative border-b border-line ${t.locked ? "locked-lane" : ""} ${drag?.track === t.id && drag.track !== drag.from ? "bg-raised/60" : ""}`}
              onPointerDown={(e) => {
                if (e.button === 0 && e.target === e.currentTarget) marquee.begin(e);
              }}
              onPointerMove={marquee.move} onPointerUp={marquee.end} onPointerCancel={marquee.end}
            >
              {t.clips.filter((c) => clipEnd(c) > from && c.start < to).map((c) => (
                <ClipBox
                  key={c.id} clip={c} kind={t.kind} project={project} scale={scale} from={from} to={to}
                  selected={chosen.has(c.id)} dimmed={silent(t)} locked={t.locked}
                  drag={dragOf(c, drag)}
                  onPointerDown={(e) => begin(e, c.id, t.id)} onPointerMove={track} onPointerUp={drop}
                  onPointerCancel={() => setDrag(null)} onContextMenu={(e) => openMenu(e, c.id)}
                />
              ))}
              {!drag && <TransitionMarks project={project} track={t} scale={scale} from={from} to={to} />}
            </div>
          ))}
          {end === 0 && !mediaDrag && (
            <p className="pointer-events-none absolute left-0 top-16 text-center text-sm text-muted" style={{ width: view.width }}>
              ลากไฟล์จากด้านบนมาวางที่นี่ หรือดับเบิลคลิกที่ไฟล์
            </p>
          )}
          {marker !== null && (
            <div data-testid="marker" className="pointer-events-none absolute inset-y-0 z-20 w-0.5 bg-ink" style={{ left: marker * scale - 1 }} />
          )}
          <Playhead scale={scale} />
        </div>
      </div>
      {menu && <ContextMenu request={menu} onClose={closeMenu} />}
      {marquee.box && (
        <div
          data-testid="marquee" className="pointer-events-none fixed z-40 border border-accent bg-accent/10"
          style={{
            left: Math.min(marquee.box.x0, marquee.box.x1), top: Math.min(marquee.box.y0, marquee.box.y1),
            width: Math.abs(marquee.box.x1 - marquee.box.x0), height: Math.abs(marquee.box.y1 - marquee.box.y0),
          }}
        />
      )}
      {mediaDrag && (
        <div
          className="pointer-events-none fixed z-50 rounded-md border border-line bg-raised px-3 py-1.5 text-sm shadow-xl"
          style={{ left: mediaDrag.x + 12, top: mediaDrag.y + 12 }}
        >
          {[mediaDrag.folders > 0 && `${mediaDrag.folders} โฟลเดอร์`, mediaDrag.ids.length > 0 && `${mediaDrag.ids.length} ไฟล์`].filter(Boolean).join(" · ")}
        </div>
      )}
    </div>
  );
}

/** แถบบอกช่วงที่ Transition ทำงาน คลิกเพื่อเลือกคลิปแล้วปรับในแผงรายละเอียด */
function TransitionMarks({ project, track, scale, from, to }: { project: Project; track: Track; scale: number; from: number; to: number }) {
  const views = useApp((s) => s.view?.transitions);
  const catalog = useEffectCatalog();
  const sound = track.kind === "audio";
  if (!views) return null;
  return views.filter((v) => v.end > from && v.start < to).map((v) => {
    const clip = track.clips.find((c) => c.id === v.clip);
    const kind = clip?.transitions?.[v.edge]?.kind;
    if (!clip || !kind) return null;
    const name = sound && kind === "crossDissolve" ? "Crossfade" : catalog?.transitions.find((t) => t.kind === kind)?.label ?? "";
    const held = v.heldBefore + v.heldAfter > 0;
    return (
      <button
        key={v.clip + v.edge} type="button" tabIndex={-1} disabled={track.locked} {...(sound ? { "data-sound-transition": kind } : { "data-transition": kind })}
        aria-label={sound ? `${name} ของเสียง` : `Transition ${name}`} title={held ? `${name} (${sound ? "เสียงสำรองไม่พอ" : "มีช่วงที่ภาพค้าง"})` : name}
        className={`absolute top-0.5 z-10 h-4 overflow-hidden rounded-sm border border-black/60 bg-ink/80 px-1 text-left text-[10px] leading-3.5 whitespace-nowrap text-base-bg ${silent(track) ? "opacity-40" : ""}`}
        style={{ left: v.start * scale, width: Math.max(4, (v.end - v.start) * scale) }}
        onClick={() => useApp.setState({ clipTab: sound ? "sound" : "effects", textTab: "effects", clips: new Set(linkedIds(project, v.clip)), selection: new Set(), anchor: null })}
      >
        {(v.end - v.start) * scale > 40 && (held ? `⚠ ${name}` : name)}
      </button>
    );
  });
}

/** เลือกแทร็กเสียงของไฟล์ แยก และรวมเสียงกับคลิปที่คลิก */
function soundMenu(project: Project, id: string): (CommandId | MenuEntry)[] {
  const clip = allClips(project).find((c) => c.id === id);
  const media = project.media.find((m) => m.id === clip?.mediaId);
  const sounds = media ? soundsOf(media) : [];
  if (!media || sounds.length === 0) return [];
  const group = new Set(linkedIds(project, id));
  const visual = allClips(project, "visual").some((c) => group.has(c.id));
  const chosen = chosenSounds(project, id);
  const choose = async (wanted: number[]) => {
    await actions.editTimeline({ type: "setSounds", clip: id, sounds: wanted });
    // ถ้าเอาเสียงที่คลิกออก ให้เลือกคลิปที่เหลือในชุดเดิม
    const after = useApp.getState().view?.project;
    const left = after && allClips(after).find((c) => group.has(c.id));
    if (left) selectClips(new Set(linkedIds(after, left.id)), false);
  };
  const entries: (CommandId | MenuEntry)[] = [];
  if (sounds.length > 1 || visual) {
    entries.push({ heading: sounds.length > 1 ? `เสียงในไฟล์ (${sounds.length} แทร็ก)` : "เสียงในไฟล์" });
    sounds.forEach((_, i) => {
      const checked = chosen.includes(i);
      entries.push({
        label: soundName(media, i), checked,
        // คลิปที่ไม่เหลือทั้งภาพและเสียงคือการลบคลิป
        disabled: checked && !visual && chosen.length === 1,
        run: () => void choose(checked ? chosen.filter((s) => s !== i) : [...chosen, i]),
      });
    });
    if (chosen.length < sounds.length && sounds.length > 1) {
      entries.push({ label: "ใช้เสียงทุกแทร็ก", icon: AudioLines, run: () => void choose(sounds.map((_, i) => i)) });
    }
  }
  entries.push({ heading: "เสียงกับคลิป" }, "unlinkSound");
  if (allClips(project, "audio").some((c) => c.id === id) && group.size > 2) {
    entries.push({ label: "แยกเฉพาะเสียงนี้", icon: Unlink2, run: () => void unlink([id], [id]) });
  }
  entries.push("linkSound");
  return entries;
}

/** ตำแหน่งชั่วคราวของคลิประหว่างลาก */
function dragOf(clip: Clip, drag: Drag | null): { mode: Mode; to: number; dy: number } | null {
  if (drag?.to == null || !drag.group.has(clip.id)) return null;
  if (!drag.many) return { mode: drag.mode, to: drag.to, dy: clip.id === drag.id ? drag.dy : 0 };
  return { mode: "move", to: clip.start + drag.to - drag.anchor, dy: 0 };
}

interface Box {
  x0: number;
  y0: number;
  x1: number;
  y1: number;
  /** คลิปที่เลือกไว้ก่อน เมื่อกด Ctrl ค้าง */
  base: ReadonlySet<string>;
}

/** ลากกรอบบนที่ว่างเพื่อเลือกคลิปที่กรอบแตะ */
function useMarquee(project: Project) {
  const [box, setBox] = useState<Box | null>(null);
  const begin = (e: PointerEvent<HTMLElement>) => {
    e.currentTarget.setPointerCapture(e.pointerId);
    const base = e.ctrlKey ? useApp.getState().clips : new Set<string>();
    setBox({ x0: e.clientX, y0: e.clientY, x1: e.clientX, y1: e.clientY, base });
    if (!e.ctrlKey) selectClips(new Set(), false);
  };
  const move = (e: PointerEvent<HTMLElement>) => {
    if (!box) return;
    const next = { ...box, x1: e.clientX, y1: e.clientY };
    setBox(next);
    if (Math.hypot(next.x1 - next.x0, next.y1 - next.y0) < DRAG_PIXELS) return;
    const [left, right] = [Math.min(next.x0, next.x1), Math.max(next.x0, next.x1)];
    const [top, bottom] = [Math.min(next.y0, next.y1), Math.max(next.y0, next.y1)];
    const touched = [...document.querySelectorAll<HTMLElement>("[data-testid=timeline] [role=option]")]
      .filter((element) => {
        const r = element.getBoundingClientRect();
        return r.left < right && left < r.right && r.top < bottom && top < r.bottom;
      })
      .flatMap((element) => linkedIds(project, element.dataset.id ?? ""));
    const clips = new Set([...next.base, ...touched]);
    useApp.setState({ clips, selection: new Set(), anchor: null });
  };
  const end = () => setBox(null);
  return { box, begin, move, end };
}

/** track ที่ไม่ปรากฏในผลลัพธ์ */
function silent(track: Track): boolean {
  return track.kind === "visual" ? track.hidden : track.muted;
}

/** ตำแหน่งแนวตั้งของ track ใน Timeline */
function top(id: string): number {
  const lane = document.querySelector<HTMLElement>(`[data-track="${id}"]`);
  return lane?.offsetTop ?? 0;
}

function selectClips(group: ReadonlySet<string>, toggle: boolean) {
  const { clips } = useApp.getState();
  let next = new Set(group);
  if (toggle) {
    const [first] = group;
    next = new Set(clips);
    const remove = first !== undefined && clips.has(first);
    for (const id of group) {
      if (remove) next.delete(id);
      else next.add(id);
    }
  } else if (group.size > 0 && [...group].every((id) => clips.has(id))) {
    return;
  }
  useApp.setState({ clips: next, selection: new Set(), anchor: null });
}

function Ruler({ from, to, scale, project }: { from: number; to: number; scale: number; project: Project }) {
  const rate = project.settings.frameRate;
  const step = rulerStep(scale, rate);
  const marks = [];
  for (let f = Math.max(0, Math.floor(from / step) * step); f < to; f += step) marks.push(f);
  const scrub = (e: PointerEvent<HTMLElement>) => {
    if (e.type === "pointerdown") {
      if (e.button !== 0) return;
      e.currentTarget.setPointerCapture(e.pointerId);
      if (usePlayer.getState().playing) player.pause();
    } else if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
    player.seek(frameAtX(e.clientX));
  };
  return (
    <div
      data-testid="ruler" onPointerDown={scrub} onPointerMove={scrub}
      className="relative h-7 cursor-ew-resize overflow-hidden border-b border-line bg-panel text-[11px] text-muted tabular-nums select-none"
    >
      {marks.map((f) => (
        <span key={f} className="pointer-events-none absolute inset-y-0 border-l border-line pt-1 pl-1" style={{ left: f * scale }}>
          {formatTimecode(f, rate)}
        </span>
      ))}
    </div>
  );
}

function Playhead({ scale }: { scale: number }) {
  const frame = usePlayer((s) => s.frame);
  const playing = usePlayer((s) => s.playing);
  const line = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // เล่นจนสุดขอบจอแล้วเลื่อนไปหน้าถัดไป
    const box = line.current?.parentElement?.parentElement;
    if (!box || !playing) return;
    const x = frame * scale - box.scrollLeft;
    if (x < 0 || x > box.clientWidth - 24) box.scrollLeft = Math.max(0, frame * scale - 48);
  }, [frame, playing, scale]);
  return (
    <div
      ref={line} data-testid="playhead"
      className="pointer-events-none absolute inset-y-0 z-30 w-px bg-accent before:absolute before:top-0 before:-left-1.5 before:h-3 before:w-3 before:rounded-b-full before:bg-accent"
      style={{ left: frame * scale }}
    />
  );
}
