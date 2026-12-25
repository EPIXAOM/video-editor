import { ArrowRightToLine, Clapperboard, PencilLine, Trash2 } from "lucide-react";
import { type MouseEvent, type PointerEvent, useEffect, useState } from "react";
import { Button } from "../components/Button";
import type { MenuEntry } from "../components/ContextMenu";
import { Modal } from "../components/Modal";
import { TimecodeField } from "../components/TimecodeField";
import type { Marker } from "../generated/Marker";
import type { MarkerColor } from "../generated/MarkerColor";
import type { Project } from "../generated/Project";
import { useApp } from "../stores/app";
import { exporter } from "../stores/export";
import { MARKER_COLORS, markers, useMarkers } from "../stores/markers";
import { player, usePlayer } from "../stores/player";
import { frameAtX, useTimeline } from "../stores/timeline";
import { formatTimecode, markerName, snap, snapPoints } from "./geometry";

const DRAG_PIXELS = 4;
const SNAP_PIXELS = 8;

type Part = "body" | "start" | "end" | "new";
interface MarkerDrag {
  /** null คือกำลังลากสร้างช่วงใหม่ */
  marker: Marker | null;
  part: Part;
  /** เฟรมที่กดเมาส์ลง */
  from: number;
  x: number;
  /** null จนกว่าจะขยับพอนับเป็นการลาก */
  now: { start: number; length: number } | null;
}

/** ผลของการลากไปที่ `frame` ขอบที่ลากข้ามอีกฝั่งกลายเป็นขอบตรงข้าม */
function dragged({ marker, part, from }: MarkerDrag, frame: number, fix: (frame: number, edges: number[]) => number) {
  if (marker && part === "body") {
    const start = Math.max(0, fix(marker.start + frame - from, [0, marker.length]));
    return { start, length: marker.length };
  }
  const moved = Math.max(0, fix(frame, [0]));
  const still = !marker ? from : part === "start" ? marker.start + marker.length : marker.start;
  return { start: Math.min(moved, still), length: Math.abs(moved - still) };
}

/** แถบใต้ไม้บรรทัด ลากบนที่ว่างเพื่อกำหนดช่วง ดับเบิลคลิกเพื่อปักจุด */
export function MarkerStrip({ project, scale, from, to, openMenu }: {
  project: Project; scale: number; from: number; to: number; openMenu: (e: MouseEvent, items: MenuEntry[]) => void;
}) {
  const [drag, setDrag] = useState<MarkerDrag | null>(null);
  const rate = project.settings.frameRate;
  const list = project.markers ?? [];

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

  const fixer = (e: PointerEvent, own: string | null) => (frame: number, edges: number[]) => {
    const snapping = useTimeline.getState().snapping && !e.altKey;
    const points = snapPoints({ ...project, markers: list.filter((m) => m.id !== own) }, new Set(), usePlayer.getState().frame);
    return snap(frame, edges, points, snapping ? SNAP_PIXELS / scale : -1).frame;
  };
  const begin = (e: PointerEvent<HTMLElement>, marker: Marker | null) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    const part = marker ? ((e.target as HTMLElement).dataset.part as Part | undefined) ?? "body" : "new";
    // จุดเริ่มของช่วงใหม่ดูดติดด้วย จะได้คลุมคลิปพอดี
    const at = frameAtX(e.clientX);
    setDrag({ marker, part, from: marker ? at : Math.max(0, fixer(e, null)(at, [0])), x: e.clientX, now: null });
  };
  const move = (e: PointerEvent) => {
    if (!drag || (!drag.now && Math.abs(e.clientX - drag.x) < DRAG_PIXELS)) return;
    setDrag({ ...drag, now: dragged(drag, frameAtX(e.clientX), fixer(e, drag.marker?.id ?? null)) });
  };
  const drop = () => {
    setDrag(null);
    if (!drag) return;
    const { marker, now } = drag;
    // คลิกเฉย ๆ คือไปที่ Marker เหมือนคลิกไม้บรรทัด
    if (!now) return player.seek(marker ? marker.start : drag.from);
    if (marker) void markers.set(marker.id, now);
    else if (now.length > 0) void markers.add(now);
  };
  const handlers = { onPointerMove: move, onPointerUp: drop, onPointerCancel: () => setDrag(null) };

  const menu = (marker: Marker): MenuEntry[] => [
    { label: "ไปที่ต้น Marker", icon: ArrowRightToLine, run: () => player.seek(marker.start) },
    { label: "แก้ชื่อ สี และเวลา", icon: PencilLine, run: () => markers.edit(marker.id) },
    {
      label: "ส่งออกเฉพาะช่วงนี้", icon: Clapperboard, disabled: marker.length === 0,
      run: () => exporter.open({ start: marker.start, end: marker.start + marker.length }, marker.id),
    },
    { label: "ลบ Marker", icon: Trash2, run: () => void markers.remove(marker.id) },
  ];
  const shown = (m: Marker) => (drag?.marker?.id === m.id && drag.now ? { ...m, ...drag.now } : m);

  return (
    <div
      data-testid="marker-strip" title="ลากบนแถบนี้เพื่อกำหนดช่วง ดับเบิลคลิกเพื่อปักจุด"
      className="relative h-5 cursor-crosshair overflow-hidden border-b border-line bg-base-bg text-[11px] select-none"
      onPointerDown={(e) => begin(e, null)} {...handlers}
      onDoubleClick={(e) => {
        if (e.target === e.currentTarget) void markers.add({ start: frameAtX(e.clientX) });
      }}
    >
      {list.map(shown).filter((m) => m.start + m.length >= from && m.start <= to).map((m) => {
        const name = markerName(m, list);
        const { css } = MARKER_COLORS[m.color];
        const time = formatTimecode(m.start, rate);
        const range = m.length > 0;
        const label = range ? `${name} ช่วง ${time} ถึง ${formatTimecode(m.start + m.length, rate)}` : `${name} จุด ${time}`;
        return (
          <div
            key={m.id} role="button" tabIndex={-1} aria-label={label} title={`${label}\nดับเบิลคลิกเพื่อแก้ คลิกขวาเพื่อดูคำสั่ง`} data-marker={m.id}
            data-start={m.start} data-length={m.length}
            className="absolute inset-y-0.5 cursor-grab"
            style={{ left: range ? m.start * scale : m.start * scale - 5, width: range ? Math.max(6, m.length * scale) : 10 }}
            onPointerDown={(e) => begin(e, m)} {...handlers}
            onDoubleClick={(e) => {
              e.stopPropagation();
              markers.edit(m.id);
            }}
            onContextMenu={(e) => openMenu(e, menu(m))}
          >
            {range ? (
              <div className="pointer-events-none h-full overflow-hidden rounded-sm px-2 leading-4 whitespace-nowrap text-base-bg" style={{ background: css }}>
                {m.length * scale > 40 && name}
              </div>
            ) : (
              <div className="pointer-events-none mx-auto h-full w-2.5 rounded-t-sm [clip-path:polygon(0_0,100%_0,100%_60%,50%_100%,0_60%)]" style={{ background: css }} />
            )}
            {range && <span data-part="start" className="absolute inset-y-0 left-0 w-1.5 cursor-ew-resize" />}
            <span data-part="end" className={`absolute inset-y-0 w-1.5 cursor-ew-resize ${range ? "right-0" : "-right-1.5"}`} />
          </div>
        );
      })}
      {drag?.part === "new" && drag.now && (
        <div
          data-testid="marker-new" className="pointer-events-none absolute inset-y-0.5 rounded-sm opacity-80"
          style={{ left: drag.now.start * scale, width: drag.now.length * scale, background: MARKER_COLORS.blue.css }}
        />
      )}
    </div>
  );
}

/** แนวของ Marker ลงมาถึงคลิป ช่วงเป็นพื้นจาง จุดเป็นเส้น */
export function MarkerGuides({ project, scale, from, to }: { project: Project; scale: number; from: number; to: number }) {
  return (project.markers ?? []).filter((m) => m.start + m.length >= from && m.start <= to).map((m) => {
    const { css } = MARKER_COLORS[m.color];
    return (
      <div
        key={m.id} aria-hidden className="pointer-events-none absolute inset-y-0 z-10 border-l border-dashed"
        style={{
          left: m.start * scale, width: m.length * scale, borderColor: css,
          ...(m.length > 0 ? { borderRight: `1px dashed ${css}`, background: `color-mix(in srgb, ${css} 9%, transparent)` } : {}),
        }}
      />
    );
  });
}

export function MarkerDialog() {
  const id = useMarkers((s) => s.editing);
  const project = useApp((s) => s.view?.project);
  const marker = project?.markers?.find((m) => m.id === id);
  if (!project || !marker) return null;
  return <Editing key={marker.id} marker={marker} project={project} />;
}

function Editing({ marker, project }: { marker: Marker; project: Project }) {
  const [name, setName] = useState(marker.name);
  const [color, setColor] = useState<MarkerColor>(marker.color);
  const [start, setStart] = useState(marker.start);
  const [end, setEnd] = useState(marker.start + marker.length);
  const rate = project.settings.frameRate;
  const close = () => markers.edit(null);
  const field = "h-9 w-full";
  return (
    <Modal title="แก้ Marker" onClose={close}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          close();
          void markers.set(marker.id, { name, color, start, length: end - start });
        }}
      >
        <label className="mt-4 grid gap-1 text-sm">
          ชื่อ
          <input
            autoFocus value={name} maxLength={80} placeholder={markerName({ ...marker, name: "" }, project.markers ?? [])}
            className="h-9 rounded-md bg-raised px-3" onFocus={(e) => e.target.select()} onChange={(e) => setName(e.target.value)}
          />
        </label>
        <div role="radiogroup" aria-label="สี" className="mt-4 flex gap-2">
          {Object.entries(MARKER_COLORS).map(([key, { label, css }]) => (
            <button
              key={key} type="button" role="radio" aria-checked={color === key} aria-label={label} title={label}
              className={`size-7 rounded-full border-2 ${color === key ? "border-ink" : "border-transparent"}`} style={{ background: css }}
              onClick={() => setColor(key as MarkerColor)}
            />
          ))}
        </div>
        <div className="mt-4 grid grid-cols-2 gap-3 text-sm">
          <label className="grid gap-1">
            เริ่ม
            <TimecodeField
              value={start} rate={rate} label="เวลาเริ่มของ Marker" className={field}
              onCommit={(frame) => {
                // เลื่อนต้นของจุดเดียวคือย้ายทั้งจุด
                setEnd(end === start ? frame : Math.max(frame, end));
                setStart(frame);
              }}
            />
          </label>
          <label className="grid gap-1">
            จบ
            <TimecodeField value={end} rate={rate} label="เวลาจบของ Marker" className={field} onCommit={(frame) => setEnd(Math.max(start, frame))} />
          </label>
        </div>
        <p className="mt-2 text-xs text-muted">{end > start ? `ช่วงยาว ${formatTimecode(end - start, rate)}` : "จุดเดียว ตั้งเวลาจบให้หลังเวลาเริ่มเพื่อเปลี่ยนเป็นช่วง"}</p>
        <div className="mt-6 flex justify-end gap-2">
          <Button
            variant="quiet" className="mr-auto"
            onClick={() => {
              close();
              void markers.remove(marker.id);
            }}
          >
            ลบ Marker
          </Button>
          <Button variant="quiet" onClick={close}>ยกเลิก</Button>
          <Button type="submit" variant="primary">บันทึก</Button>
        </div>
      </form>
    </Modal>
  );
}
