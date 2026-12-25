import { type PointerEvent, useEffect, useRef, useState } from "react";
import type { AudioFilter } from "../generated/AudioFilter";
import type { TimelineCommand } from "../generated/TimelineCommand";
import { useEdit } from "../editor/edit";
import { api } from "../services/api";
import { startGesture } from "../services/gesture";

const [WIDTH, HEIGHT, RANGE] = [300, 120, 26];
const [LOW, HIGH] = [20, 20_000];
const POINTS = Array.from({ length: 121 }, (_, i) => LOW * (HIGH / LOW) ** (i / 120));

const xOf = (frequency: number) => (Math.log(frequency / LOW) / Math.log(HIGH / LOW)) * WIDTH;
const yOf = (db: number) => HEIGHT / 2 - (Math.max(-RANGE, Math.min(RANGE, db)) / RANGE) * (HEIGHT / 2);

const BANDS = [
  { name: "ทุ้ม", frequency: "lowFrequency", gain: "lowGain" },
  { name: "กลาง", frequency: "midFrequency", gain: "midGain" },
  { name: "แหลม", frequency: "highFrequency", gain: "highGain" },
];

/** เส้นผลจริงของ Filter ความถี่ ลากจุดเพื่อปรับความถี่และ Gain */
export function ResponseGraph({ filter, sampleRate, command }: {
  filter: AudioFilter; sampleRate: number; command: (values: [string, number][]) => TimelineCommand;
}) {
  const edit = useEdit();
  const svg = useRef<SVGSVGElement>(null);
  const [curve, setCurve] = useState<number[]>([]);
  const drag = useRef<ReturnType<typeof startGesture> | null>(null);
  const values = JSON.stringify(filter.params);
  useEffect(() => {
    let alive = true;
    // กราฟเป็นส่วนเสริม ถ้าคำนวณไม่ได้ก็ยังปรับค่าในช่องได้
    api.filterResponse(filter, sampleRate, POINTS).then((c) => alive && setCurve(c)).catch(() => undefined);
    return () => {
      alive = false;
    };
    // ค่าเป็นข้อความเดียวกันคือ Filter เดิม แม้ Project เป็นชุดใหม่
  }, [filter.kind, values, sampleRate]);

  const value = (key: string) => filter.params[key] ?? 0;
  const equalizer = filter.kind === "equalizer";
  const bands = equalizer ? BANDS : [{ name: "ตัด", frequency: "frequency", gain: null }];

  const move = (e: PointerEvent, band: (typeof bands)[number]) => {
    const box = svg.current?.getBoundingClientRect();
    if (!box || !drag.current) return;
    const at = Math.min(1, Math.max(0, (e.clientX - box.left) / box.width));
    const db = (0.5 - (e.clientY - box.top) / box.height) * 2 * RANGE;
    const change: [string, number][] = [[band.frequency, Math.round(LOW * (HIGH / LOW) ** at)]];
    if (band.gain) change.push([band.gain, Math.round(db * 2) / 2]);
    drag.current.send(command(change));
  };
  const end = () => {
    void drag.current?.end();
    drag.current = null;
  };

  const line = curve.map((db, i) => `${xOf(POINTS[i] as number).toFixed(1)},${yOf(db).toFixed(1)}`).join(" ");
  return (
    <svg
      ref={svg} viewBox={`0 0 ${WIDTH} ${HEIGHT}`} role="img" aria-label="กราฟความถี่" data-curve={curve.length > 0 ? "ready" : undefined}
      className="my-1 block w-full touch-none rounded bg-base-bg select-none"
    >
      {[100, 1000, 10_000].map((f) => (
        <g key={f}>
          <line x1={xOf(f)} x2={xOf(f)} y1={0} y2={HEIGHT} className="stroke-line" strokeWidth={0.7} />
          <text x={xOf(f) + 2} y={HEIGHT - 3} className="fill-muted" fontSize={8}>{f >= 1000 ? `${f / 1000}k` : f}</text>
        </g>
      ))}
      {[-12, 0, 12].map((db) => (
        <g key={db}>
          <line x1={0} x2={WIDTH} y1={yOf(db)} y2={yOf(db)} className="stroke-line" strokeWidth={db === 0 ? 1.4 : 0.7} />
          <text x={2} y={yOf(db) - 2} className="fill-muted" fontSize={8}>{db}</text>
        </g>
      ))}
      <polyline points={line} fill="none" className="stroke-accent" strokeWidth={1.8} />
      {bands.map((band) => (
        <circle
          key={band.name} data-band={band.name} r={5.5} className="cursor-grab fill-ink stroke-base-bg" strokeWidth={1.5}
          cx={xOf(Math.max(LOW, value(band.frequency)))} cy={yOf(band.gain ? value(band.gain) : -3)}
          onPointerDown={(e) => {
            if (e.button !== 0) return;
            e.currentTarget.setPointerCapture(e.pointerId);
            drag.current = startGesture(edit);
          }}
          onPointerMove={(e) => move(e, band)} onPointerUp={end} onPointerCancel={end}
        >
          <title>{`${band.name}: ลากเพื่อปรับความถี่${band.gain ? "และ Gain" : ""}`}</title>
        </circle>
      ))}
    </svg>
  );
}
