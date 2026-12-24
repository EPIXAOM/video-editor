import { ParamRow, digitsOf } from "../editor/ParamRow";
import { type GradeTarget, paramOf, setParam } from "./grade";

/** แถวปรับค่าหนึ่งค่าของ Color พร้อมแถบเลื่อน */
export function ValueRow({ target, name, label, full, track }: {
  target: GradeTarget; name: string; label?: string;
  /** ชื่อเต็มเมื่อข้อความหน้าช่องซ้ำกับแถวอื่น */
  full?: string;
  /** สีของแถบเลื่อน บอกทิศของสี */
  track?: string;
}) {
  const spec = target.specs.get(name);
  if (!spec) return null;
  const ids = { clip: target.clip.id, effect: target.effect, key: name };
  return (
    <ParamRow
      clip={target.clip} at={target.at} slider={track ?? true}
      binding={{
        key: name, label: label ?? spec.label, name: full ?? spec.label, unit: spec.unit, min: spec.min, max: spec.max,
        drag: spec.step, digits: digitsOf(spec.step), initial: spec.default, param: paramOf(target, name),
        set: (value, frame) => ({ ...setParam(target, name, value), frame }) as ReturnType<typeof setParam>,
        toggle: (frame) => ({ type: "toggleEffectKeyframe", ...ids, frame }),
        reset: () => ({ type: "resetEffect", ...ids }),
      }}
    />
  );
}
