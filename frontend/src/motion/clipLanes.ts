import { effectBinding, paramOf, specOf } from "../editor/EffectsPanel";
import { transformBinding } from "../editor/TransformPanel";
import type { Clip } from "../generated/Clip";
import { animated, transformOf } from "../keyframes";
import type { EffectCatalog } from "../services/api";
import { CROPS, type LaneGroup, MAIN } from "./lanes";

/** ค่าตัดขอบและค่าสีมีจำนวนมาก แสดงเฉพาะตัวที่มี Keyframe */
export function lanesOf(clip: Clip, catalog: EffectCatalog): LaneGroup[] {
  const transform = transformOf(clip);
  const kinds = [...MAIN, ...CROPS.filter((k) => animated(transform[k]))];
  const picture: LaneGroup = {
    id: "transform", title: "ภาพ",
    lanes: kinds.map((param) => ({ id: param, target: { type: "transform", param }, binding: transformBinding(param, clip, [clip.id]) })),
  };
  const effects = (clip.effects ?? []).flatMap((effect): LaneGroup[] => {
    const spec = specOf(catalog, effect.kind);
    if (!spec) return [];
    const shown = [catalog.intensity, ...spec.params].filter(
      (p) => p.choices.length === 0 && (effect.kind !== "grade" || p === catalog.intensity || animated(paramOf(effect, p))),
    );
    return [{
      id: effect.id, title: spec.label,
      lanes: shown.map((p) => ({
        id: `${effect.id}.${p.key}`, target: { type: "effect", effect: effect.id, key: p.key }, binding: effectBinding(p, effect, clip, spec.label),
      })),
    }];
  });
  return [picture, ...effects];
}
