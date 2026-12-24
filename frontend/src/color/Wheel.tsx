import { type KeyboardEvent, type PointerEvent, useRef, useState } from "react";
import { keyframeAt, paramAt } from "../keyframes";
import { startGesture } from "../services/gesture";
import { KeyButton } from "../editor/ParamRow";
import { type GradeTarget, isChanged, paramOf, resetAll, setParam } from "./grade";
import { ValueRow } from "./ValueRow";

const LIMIT = 100;
/** ลากในวงล้อช้ากว่าเมาส์ เพื่อปรับสีทีละน้อยได้ กด Shift ค้างไว้เพื่อให้ตามเมาส์ */
const FINE = 0.4;

type Spot = { x: number; y: number };

function inside({ x, y }: Spot): Spot {
  const far = Math.max(1, Math.hypot(x, y) / LIMIT);
  return { x: Math.round(x / far), y: Math.round(y / far) };
}

/** วงล้อสีหนึ่งวง ลากจุดไปทางสีที่ต้องการเพิ่ม แถวล่างปรับความสว่างของช่วงนั้น */
export function Wheel({ target, name, label, hint }: { target: GradeTarget; name: string; label: string; hint: string }) {
  const disc = useRef<HTMLDivElement>(null);
  const drag = useRef<{ x: number; y: number; at: Spot; gesture: ReturnType<typeof startGesture> } | null>(null);
  // ตำแหน่งระหว่างลาก จุดจึงตามมือโดยไม่ต้องรอ Rust
  const [live, setLive] = useState<Spot | null>(null);
  const keys = [`${name}X`, `${name}Y`] as const;
  const local = target.at - target.clip.start;
  const spot = live ?? { x: paramAt(paramOf(target, keys[0]), local), y: paramAt(paramOf(target, keys[1]), local) };
  const move = (to: Spot) => [setParam(target, keys[0], to.x), setParam(target, keys[1], to.y)];

  const down = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { x: e.clientX, y: e.clientY, at: spot, gesture: startGesture() };
  };
  const drags = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    const radius = (disc.current?.clientWidth ?? 0) / 2;
    if (!d || radius === 0) return;
    const speed = (LIMIT / radius) * (e.shiftKey ? 1 : FINE);
    d.at = { x: d.at.x + (e.clientX - d.x) * speed, y: d.at.y - (e.clientY - d.y) * speed };
    (d.x = e.clientX), (d.y = e.clientY);
    const next = inside(d.at);
    if (Math.hypot(d.at.x, d.at.y) > LIMIT) d.at = next;
    setLive(next);
    d.gesture.send(...move(next));
  };
  const up = () => {
    const d = drag.current;
    drag.current = null;
    void d?.gesture.end().then(() => {
      if (!drag.current) setLive(null);
    });
  };
  const press = (e: KeyboardEvent) => {
    const step = e.shiftKey ? 10 : 1;
    const by = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] }[e.key];
    if (!by) return;
    e.preventDefault();
    e.stopPropagation();
    startGesture().send(...move(inside({ x: spot.x + (by[0] as number), y: spot.y + (by[1] as number) })));
  };

  const keyed = keys.filter((k) => keyframeAt(paramOf(target, k), local));
  const both = keyed.length === keys.length;
  const toggle = () =>
    startGesture().send(
      ...keys.filter((k) => both || !keyed.includes(k)).map((key) => ({
        type: "toggleEffectKeyframe" as const, clip: target.clip.id, effect: target.effect, key, frame: target.at,
      })),
    );
  const all = [...keys, `${name}Master`];
  return (
    <section aria-label={label} className="min-w-0 rounded-md border border-line p-2">
      <div className="flex items-center gap-1">
        <h4 className="flex-1 truncate font-medium" title={hint}>{label}</h4>
        <KeyButton label={`Keyframe ของสี ${label}`} disabled={false} onClick={toggle}>{both ? "◆" : "◇"}</KeyButton>
        <KeyButton label={`คืนค่าเริ่มต้นของ ${label}`} disabled={!all.some((k) => isChanged(target, k))} onClick={() => resetAll(target, all)}>↺</KeyButton>
      </div>
      <div
        ref={disc} role="application" tabIndex={0} data-wheel={name}
        aria-label={`วงล้อสี ${label} แนวนอน ${Math.round(spot.x)} แนวตั้ง ${Math.round(spot.y)} ใช้ปุ่มลูกศรเพื่อปรับ`}
        title={`${hint} · ลากเพื่อปรับ (Shift: เร็วขึ้น) ดับเบิลคลิกเพื่อคืนสี`}
        className="color-wheel relative mx-auto my-2 aspect-square w-full max-w-36 cursor-grab touch-none rounded-full active:cursor-grabbing"
        onPointerDown={down} onPointerMove={drags} onPointerUp={up} onPointerCancel={up}
        onDoubleClick={() => resetAll(target, [...keys])} onKeyDown={press}
      >
        <span
          data-puck className="pointer-events-none absolute size-3.5 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-white shadow-[0_0_0_1px_black]"
          style={{ left: `${50 + spot.x / 2}%`, top: `${50 - spot.y / 2}%` }}
        />
      </div>
      <ValueRow target={target} name={`${name}Master`} label="สว่าง" full={`ความสว่างของ ${label}`} />
    </section>
  );
}
