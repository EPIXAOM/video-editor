import { type KeyboardEvent, type PointerEvent, useRef, useState } from "react";
import { startGesture } from "../services/gesture";
import { type CurvePoint, addPoint, curveAt, movePoint, removePoint } from "./curve";
import { type GradeTarget, curveOf, setCurve } from "./grade";

const STRAIGHT: CurvePoint[] = [[0, 0], [1, 1]];
/** เส้นตามสีเริ่มด้วยจุดที่สีหลักทั้งหก แก้สีหนึ่งจึงไม่กระทบสีอื่น */
const HUES: CurvePoint[] = [0, 1, 2, 3, 4, 5].map((i) => [Math.round((i / 6) * 1e4) / 1e4, 0.5]);
const SIZE = 256;

/**
 * เส้นโค้งหนึ่งเส้น คลิกที่ว่างเพื่อเพิ่มจุด ลากจุดเพื่อปรับ ดับเบิลคลิกหรือ Delete เพื่อลบจุด
 * `hue` คือแกนนอนเป็นสี ปลายซ้ายกับขวาคือสีเดียวกัน
 */
export function CurveEditor({ target, name, label, stroke, hue = false }: {
  target: GradeTarget; name: string; label: string; stroke: string; hue?: boolean;
}) {
  const svg = useRef<SVGSVGElement>(null);
  const drag = useRef<{ index: number; points: CurvePoint[]; gesture: ReturnType<typeof startGesture> } | null>(null);
  const [live, setLive] = useState<CurvePoint[] | null>(null);
  /** ดับเบิลคลิกที่ว่างต้องได้จุดใหม่ ไม่ใช่เพิ่มแล้วลบทันที */
  const addedAt = useRef(-Infinity);
  const [selected, setSelected] = useState<number | null>(null);
  const points = live ?? curveOf(target, name) ?? (hue ? HUES : STRAIGHT);
  const height = hue ? SIZE * 0.6 : SIZE;

  const place = (e: PointerEvent): CurvePoint => {
    const box = svg.current?.getBoundingClientRect();
    if (!box) return [0, 0];
    return [(e.clientX - box.left) / box.width, 1 - (e.clientY - box.top) / box.height];
  };
  const hold = (e: PointerEvent, index: number, from: CurvePoint[]) => {
    svg.current?.setPointerCapture(e.pointerId);
    drag.current = { index, points: from, gesture: startGesture() };
    setSelected(index);
  };
  const down = (e: PointerEvent<SVGSVGElement>) => {
    if (e.button !== 0) return;
    const added = addPoint(points, place(e), hue);
    if (!added) return;
    hold(e, added.index, added.points);
    addedAt.current = e.timeStamp;
    setLive(added.points);
    drag.current?.gesture.send(setCurve(target, name, added.points));
  };
  const move = (e: PointerEvent) => {
    const d = drag.current;
    if (!d) return;
    d.points = movePoint(d.points, d.index, place(e), hue);
    setLive(d.points);
    d.gesture.send(setCurve(target, name, d.points));
  };
  const up = () => {
    const d = drag.current;
    drag.current = null;
    void d?.gesture.end().then(() => {
      if (!drag.current) setLive(null);
    });
  };
  const once = (next: CurvePoint[]) => {
    if (next !== points) startGesture().send(setCurve(target, name, next));
  };
  const remove = (index: number) => {
    setSelected(null);
    once(removePoint(points, index, hue));
  };
  const press = (e: KeyboardEvent) => {
    const point = selected === null ? undefined : points[selected];
    if (selected === null || !point) return;
    const step = e.shiftKey ? 0.05 : 0.01;
    const by = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] }[e.key];
    if (by) once(movePoint(points, selected, [point[0] + (by[0] as number), point[1] + (by[1] as number)], hue));
    else if (e.key === "Delete" || e.key === "Backspace") remove(selected);
    else return;
    e.preventDefault();
    e.stopPropagation();
  };

  const at = curveAt(points, hue);
  const line = Array.from({ length: 129 }, (_, i) => `${(i / 128) * SIZE},${(1 - at(i / 128)) * height}`).join(" ");
  const point = selected === null ? undefined : points[selected];
  return (
    <div>
      <svg
        ref={svg} viewBox={`0 0 ${SIZE} ${height}`} tabIndex={0} role="application" data-curve={name}
        aria-label={`${label} ${points.length} จุด คลิกเพื่อเพิ่มจุด ลูกศรเพื่อย้ายจุดที่เลือก Delete เพื่อลบ`}
        className={`mx-auto block w-full cursor-crosshair touch-none overflow-visible rounded-sm bg-base-bg ${hue ? "" : "max-w-80"}`}
        onPointerDown={down} onPointerMove={move} onPointerUp={up} onPointerCancel={up} onKeyDown={press}
        // svg จับเมาส์ไว้ระหว่างกด เหตุการณ์จึงมาที่นี่ ไม่ใช่ที่จุด
        onDoubleClick={(e) => selected !== null && e.timeStamp - addedAt.current > 700 && remove(selected)}
      >
        {hue && (
          <>
            <defs>
              <linearGradient id={`hues-${name}`}>
                {["#f33", "#ff3", "#3f3", "#3ff", "#33f", "#f3f", "#f33"].map((c, i) => <stop key={i} offset={i / 6} stopColor={c} />)}
              </linearGradient>
            </defs>
            <rect width={SIZE} height={height} fill={`url(#hues-${name})`} opacity={0.28} />
          </>
        )}
        {[0.25, 0.5, 0.75].map((v) => (
          <g key={v} stroke="var(--color-line)" vectorEffect="non-scaling-stroke">
            <line x1={v * SIZE} x2={v * SIZE} y1={0} y2={height} />
            <line x1={0} x2={SIZE} y1={v * height} y2={v * height} />
          </g>
        ))}
        {!hue && <line x1={0} y1={height} x2={SIZE} y2={0} stroke="var(--color-line)" />}
        <polyline points={line} fill="none" stroke={stroke} strokeWidth={2} vectorEffect="non-scaling-stroke" pointerEvents="none" />
        {points.map(([x, y], i) => (
          <circle
            key={i} cx={x * SIZE} cy={(1 - y) * height} r={6} data-point={i}
            fill={i === selected ? "var(--color-accent)" : "var(--color-panel)"} stroke={stroke} strokeWidth={2}
            className="cursor-grab"
            onPointerDown={(e) => {
              if (e.button !== 0) return;
              e.stopPropagation();
              hold(e, i, points);
            }}
          >
            <title>ลากเพื่อปรับ ดับเบิลคลิกเพื่อลบจุด</title>
          </circle>
        ))}
      </svg>
      <p className="mt-1 h-4 text-xs text-muted tabular-nums">
        {point ? (hue ? `สี ${Math.round(point[0] * 360)}° · ${hueText(name, point[1])}` : `เข้า ${Math.round(point[0] * 100)}% → ออก ${Math.round(point[1] * 100)}%`) : ""}
      </p>
    </div>
  );
}

/** ความหมายเดียวกับ shader fx_grade */
function hueText(name: string, y: number): string {
  if (name === "hueHue") return `เปลี่ยนสี ${Math.round((y - 0.5) * 120)}°`;
  if (name === "hueSaturation") return `ความอิ่มสี ${Math.round(y * 200)}%`;
  return `ความสว่าง ${Math.round(20 + y * 160)}%`;
}
