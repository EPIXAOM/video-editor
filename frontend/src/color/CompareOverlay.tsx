import { type PointerEvent, useRef } from "react";
import { useApp } from "../stores/app";
import { color, useColor } from "../stores/color";

/** เส้นแบ่งก่อนและหลังบนจอภาพ ภาพสองฝั่งวาดใน Rust แล้ว ตรงนี้มีแค่เส้นกับข้อความ */
export function CompareOverlay() {
  const compare = useColor((s) => s.compare);
  const split = useColor((s) => s.split);
  const settings = useApp((s) => s.view?.project.settings);
  const area = useRef<SVGRectElement>(null);
  if (compare === "off" || !settings) return null;
  const { width: W, height: H } = settings;
  const text = { fontSize: H / 28, fill: "white", stroke: "black", strokeWidth: H / 280, paintOrder: "stroke" as const };
  const move = (e: PointerEvent<SVGElement>) => {
    const box = area.current?.getBoundingClientRect();
    if (!box || !e.currentTarget.hasPointerCapture(e.pointerId)) return;
    color.setSplit((e.clientX - box.left) / box.width);
  };
  const x = split * W;
  return (
    <svg viewBox={`0 0 ${W} ${H}`} data-testid="compare" className="pointer-events-none absolute inset-0 h-full w-full">
      <rect ref={area} width={W} height={H} fill="none" />
      <text x={H / 40} y={H / 18} {...text}>ก่อน</text>
      {compare === "split" && (
        <>
          <text x={W - H / 40} y={H / 18} textAnchor="end" {...text}>หลัง</text>
          <line x1={x} x2={x} y1={0} y2={H} stroke="white" strokeWidth={2} vectorEffect="non-scaling-stroke" />
          <line
            x1={x} x2={x} y1={0} y2={H} stroke="transparent" strokeWidth={18} vectorEffect="non-scaling-stroke" data-split
            className="pointer-events-auto cursor-ew-resize touch-none"
            onPointerDown={(e) => e.button === 0 && e.currentTarget.setPointerCapture(e.pointerId)} onPointerMove={move}
          >
            <title>ลากเพื่อเลื่อนเส้นแบ่ง</title>
          </line>
        </>
      )}
    </svg>
  );
}
