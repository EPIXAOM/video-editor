import type { Clip } from "../generated/Clip";
import type { ParamKind } from "../generated/ParamKind";
import { PARAMS, PARAM_KINDS, animated, frameInClip, transformOf } from "../keyframes";
import { actions } from "../stores/app";
import { usePlayer } from "../stores/player";
import { InterpolationField, type ParamBinding, ParamRow } from "./ParamRow";

const GROUPS: { title: string; kinds: ParamKind[] }[] = [
  { title: "ตำแหน่งและขนาด", kinds: ["x", "y", "scale", "rotation"] },
  { title: "ความทึบ", kinds: ["opacity"] },
  { title: "ตัดขอบ", kinds: ["cropLeft", "cropTop", "cropRight", "cropBottom"] },
];

/** ค่าของ Transform หนึ่งค่า แก้พร้อมกันทุกคลิปใน `ids` */
function binding(kind: ParamKind, clip: Clip, ids: string[]): ParamBinding {
  const info = PARAMS[kind];
  return {
    key: kind,
    label: info.label,
    name: kind.startsWith("crop") ? `ตัดขอบ${info.label}` : info.label,
    unit: info.unit,
    min: info.min,
    max: info.max,
    drag: info.drag,
    digits: kind === "x" || kind === "y" ? 0 : 1,
    initial: info.initial,
    param: transformOf(clip)[kind],
    set: (value, frame) => ({ type: "setParam", clips: ids, param: kind, value, frame }),
    toggle: (frame) => ({ type: "toggleKeyframe", clips: ids, param: kind, frame }),
    reset: () => ({ type: "resetParams", clips: ids, param: kind }),
  };
}

/**
 * ค่าภาพของคลิปภาพที่เลือก ค่าที่แสดงคือค่า ณ Playhead
 * ค่าที่มี Keyframe แล้ว แก้ที่ไหนจะได้ Keyframe ที่ตำแหน่งนั้น
 */
export function TransformPanel({ clips }: { clips: Clip[] }) {
  const playhead = usePlayer((s) => s.frame);
  const [clip] = clips;
  if (!clip) return null;
  const at = frameInClip(clip, playhead);
  const inside = at === playhead;
  const ids = clips.map((c) => c.id);
  const t = transformOf(clip);
  const changed = PARAM_KINDS.some((k) => animated(t[k]) || t[k].value !== PARAMS[k].initial);
  return (
    <section aria-label="ค่าภาพ" className="mt-4 border-t border-line pt-3">
      <div className="flex items-center justify-between">
        <h3 className="font-semibold">ภาพ</h3>
        {changed && (
          <button
            type="button" className="h-7 rounded bg-raised px-2 text-xs"
            onClick={() => void actions.editTimeline({ type: "resetParams", clips: ids })}
          >
            คืนค่าเริ่มต้นทั้งหมด
          </button>
        )}
      </div>
      {!inside && (
        <p className="mt-2 text-xs text-muted">Playhead อยู่นอกคลิป ค่าที่แสดงและที่แก้คือค่าที่ขอบคลิป</p>
      )}
      {GROUPS.map((group) => (
        <div key={group.title} role="group" aria-label={group.title} className="mt-3">
          <h4 className="mb-1 text-xs text-muted">{group.title}</h4>
          {group.kinds.map((kind) => (
            <ParamRow key={kind} binding={binding(kind, clip, ids)} clip={clip} at={at} />
          ))}
        </div>
      ))}
      <InterpolationField
        clip={clip} at={at}
        params={PARAM_KINDS.map((param) => ({
          param: t[param],
          setInterpolation: (frame, interpolation) => ({ type: "setInterpolation", clips: ids, param, frame, interpolation }),
        }))}
      />
    </section>
  );
}
