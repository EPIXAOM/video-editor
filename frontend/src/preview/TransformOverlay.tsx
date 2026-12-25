import { type PointerEvent, useEffect, useRef, useState } from "react";
import type { Clip } from "../generated/Clip";
import type { ParamKind } from "../generated/ParamKind";
import type { Project } from "../generated/Project";
import { paramAt, roundFor, transformOf } from "../keyframes";
import { startGesture } from "../services/gesture";
import { useApp } from "../stores/app";
import { usePlayer } from "../stores/player";
import { texts, useTextBox } from "../stores/text";

type Point = { x: number; y: number };

/** ขนาดของปุ่มจับเป็นพิกเซลบนจอ */
const HANDLE = 6;
const ROTATE_GAP = 26;
/** ดูดเข้ากึ่งกลางจอเมื่อห่างไม่เกินนี้ เป็นพิกเซลบนจอ */
const SNAP = 6;

/**
 * กรอบของคลิปภาพที่เลือกบนจอภาพ ลากข้างในเพื่อย้าย ลากมุมเพื่อย่อขยาย ลากจุดด้านบนเพื่อหมุน
 * กด Shift ค้างไว้: ย้ายแนวเดียว หรือหมุนทีละ 15 องศา
 * ใช้พิกัดของโปรเจกต์ผ่าน viewBox จึงตรงกับภาพที่ object-contain ไว้พอดี
 */
export function TransformOverlay() {
  const project = useApp((s) => s.view?.project);
  const selected = useApp((s) => s.clips);
  const playing = usePlayer((s) => s.playing);
  const frame = usePlayer((s) => s.frame);
  if (!project || playing) return null;
  const visual = project.tracks
    .filter((t) => t.kind === "visual" && !t.hidden && !t.locked)
    .flatMap((t) => t.clips)
    .filter((c) => selected.has(c.id));
  const [clip] = visual;
  if (visual.length !== 1 || !clip || frame < clip.start || frame >= clip.start + clip.duration) return null;
  return <Box key={clip.id} project={project} clip={clip} frame={frame} />;
}

function Box({ project, clip, frame }: { project: Project; clip: Clip; frame: number }) {
  const svg = useRef<SVGSVGElement>(null);
  const [unit, setUnit] = useState(1);
  const drag = useRef<{
    mode: "move" | "scale" | "rotate";
    from: Point;
    values: Record<ParamKind, number>;
    gesture: ReturnType<typeof startGesture>;
  } | null>(null);
  // ค่าระหว่างลาก ใช้วาดกรอบทันทีโดยไม่ต้องรอภาพจริง
  const [live, setLive] = useState<Partial<Record<ParamKind, number>> | null>(null);
  const { width: W, height: H } = project.settings;
  const written = useTextBox(clip.text);

  useEffect(() => {
    const element = svg.current;
    if (!element) return;
    const measure = () => {
      const rect = element.getBoundingClientRect();
      if (rect.width > 0 && rect.height > 0) setUnit(Math.max(W / rect.width, H / rect.height));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [W, H]);

  const t = transformOf(clip);
  const local = frame - clip.start;
  const value = (kind: ParamKind) => live?.[kind] ?? paramAt(t[kind], local);
  const media = project.media.find((m) => m.id === clip.mediaId)?.info.video;
  const fit = media ? Math.min(W / media.width, H / media.height) : 1;
  const cw = media ? media.width * fit : W;
  const ch = media ? media.height * fit : H;
  const [cl, cr] = cropPair(value("cropLeft"), value("cropRight"));
  const [ct, cb] = cropPair(value("cropTop"), value("cropBottom"));
  const scale = value("scale") / 100;
  const angle = (value("rotation") * Math.PI) / 180;
  const center = { x: W / 2 + value("x"), y: H / 2 + value("y") };
  const place = (p: Point): Point => {
    const sx = p.x * scale;
    const sy = p.y * scale;
    return {
      x: center.x + sx * Math.cos(angle) - sy * Math.sin(angle),
      y: center.y + sx * Math.sin(angle) + sy * Math.cos(angle),
    };
  };
  // กรอบของข้อความคือตัวอักษรที่เห็น ไม่ใช่ทั้งภาพ
  const { left, right, top, bottom } = written ?? {
    left: -cw / 2 + (cl / 100) * cw,
    right: cw / 2 - (cr / 100) * cw,
    top: -ch / 2 + (ct / 100) * ch,
    bottom: ch / 2 - (cb / 100) * ch,
  };
  const corners = [place({ x: left, y: top }), place({ x: right, y: top }), place({ x: right, y: bottom }), place({ x: left, y: bottom })];
  const topMiddle = place({ x: (left + right) / 2, y: top });
  // จุดหมุนอยู่เหนือขอบบนตามแนวที่หมุนแล้ว ระยะคงที่บนจอ
  const up = { x: Math.sin(angle), y: -Math.cos(angle) };
  const flip = scale < 0 ? -1 : 1;
  const knob = { x: topMiddle.x + up.x * ROTATE_GAP * unit * flip, y: topMiddle.y + up.y * ROTATE_GAP * unit * flip };

  const toProject = (e: PointerEvent): Point => {
    const element = svg.current;
    if (!element) return { x: 0, y: 0 };
    const rect = element.getBoundingClientRect();
    const offsetX = (rect.width - W / unit) / 2;
    const offsetY = (rect.height - H / unit) / 2;
    return { x: (e.clientX - rect.left - offsetX) * unit, y: (e.clientY - rect.top - offsetY) * unit };
  };

  const begin = (mode: "move" | "scale" | "rotate") => (e: PointerEvent<SVGElement>) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.currentTarget.setPointerCapture(e.pointerId);
    const values = Object.fromEntries((["x", "y", "scale", "rotation"] as ParamKind[]).map((k) => [k, value(k)])) as Record<ParamKind, number>;
    drag.current = { mode, from: toProject(e), values, gesture: startGesture() };
  };

  const move = (e: PointerEvent<SVGElement>) => {
    const d = drag.current;
    if (!d) return;
    const p = toProject(e);
    const start = { x: W / 2 + d.values.x, y: H / 2 + d.values.y };
    let next: Partial<Record<ParamKind, number>>;
    if (d.mode === "move") {
      let dx = p.x - d.from.x;
      let dy = p.y - d.from.y;
      if (e.shiftKey) {
        if (Math.abs(dx) > Math.abs(dy)) dy = 0;
        else dx = 0;
      }
      let x = d.values.x + dx;
      let y = d.values.y + dy;
      if (Math.abs(x) < SNAP * unit) x = 0;
      if (Math.abs(y) < SNAP * unit) y = 0;
      next = { x: roundFor("x", x), y: roundFor("y", y) };
    } else if (d.mode === "scale") {
      const before = Math.hypot(d.from.x - start.x, d.from.y - start.y);
      const after = Math.hypot(p.x - start.x, p.y - start.y);
      const s = before > 0 ? (d.values.scale * after) / before : d.values.scale;
      next = { scale: roundFor("scale", Math.min(1000, Math.max(0, s))) };
    } else {
      const a0 = Math.atan2(d.from.y - start.y, d.from.x - start.x);
      const a1 = Math.atan2(p.y - start.y, p.x - start.x);
      let r = d.values.rotation + ((a1 - a0) * 180) / Math.PI;
      if (e.shiftKey) r = Math.round(r / 15) * 15;
      next = { rotation: roundFor("rotation", r) };
    }
    setLive(next);
    d.gesture.send({
      type: "setParams",
      clips: [clip.id],
      values: Object.entries(next) as [ParamKind, number][],
      frame,
    });
  };

  const end = () => {
    const d = drag.current;
    drag.current = null;
    void d?.gesture.end().then(() => setLive(null));
  };

  const handlers = { onPointerMove: move, onPointerUp: end, onPointerCancel: end };
  const outline = corners.map((c) => `${c.x},${c.y}`).join(" ");
  const cursors = ["nwse-resize", "nesw-resize", "nwse-resize", "nesw-resize"];
  return (
    <svg
      ref={svg} viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="xMidYMid meet" data-testid="transform-box"
      className="pointer-events-none absolute inset-0 h-full w-full overflow-visible"
    >
      <polygon
        points={outline} fill="transparent" stroke="var(--color-accent)" strokeWidth={1.5} vectorEffect="non-scaling-stroke"
        className="pointer-events-auto cursor-move" aria-label="ลากเพื่อย้ายภาพ" role="presentation"
        onPointerDown={begin("move")} {...handlers} onDoubleClick={() => clip.text && texts.focus()}
      >
        {clip.text && <title>ลากเพื่อย้าย ดับเบิลคลิกเพื่อแก้ข้อความ</title>}
      </polygon>
      <line
        x1={topMiddle.x} y1={topMiddle.y} x2={knob.x} y2={knob.y}
        stroke="var(--color-accent)" strokeWidth={1.5} vectorEffect="non-scaling-stroke"
      />
      <circle
        cx={knob.x} cy={knob.y} r={HANDLE * unit} fill="var(--color-accent)" data-handle="rotate"
        className="pointer-events-auto cursor-grab" onPointerDown={begin("rotate")} {...handlers}
      >
        <title>ลากเพื่อหมุน (Shift: ทีละ 15°)</title>
      </circle>
      {corners.map((c, i) => (
        <rect
          key={i} x={c.x - HANDLE * unit} y={c.y - HANDLE * unit} width={HANDLE * 2 * unit} height={HANDLE * 2 * unit}
          fill="var(--color-panel)" stroke="var(--color-accent)" strokeWidth={1.5} vectorEffect="non-scaling-stroke"
          data-handle="scale" style={{ cursor: cursors[i] }}
          className="pointer-events-auto" onPointerDown={begin("scale")} {...handlers}
        >
          <title>ลากเพื่อย่อขยาย</title>
        </rect>
      ))}
    </svg>
  );
}

/** แบบเดียวกับ Rust: สองด้านรวมกันไม่เกิน 99% */
function cropPair(a: number, b: number): [number, number] {
  const x = Math.max(0, a);
  const y = Math.max(0, b);
  const over = Math.max(0, x + y - 99) / 2;
  return [x - over, y - over];
}
