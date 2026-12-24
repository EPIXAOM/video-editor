import type { Clip } from "../generated/Clip";
import type { Project } from "../generated/Project";
import { InterpolationField, ParamRow } from "../editor/ParamRow";
import { TransitionPanel } from "../editor/TransitionPanel";
import { frameInClip } from "../keyframes";
import { usePlayer } from "../stores/player";

/** ระดับเสียงของคลิปเสียงที่เลือกพร้อม Keyframe และ Crossfade เลือกหลายคลิปแล้วปรับพร้อมกันได้ */
export function ClipSoundPanel({ clips, project }: { clips: Clip[]; project: Project }) {
  const playhead = usePlayer((s) => s.frame);
  const [clip] = clips;
  if (!clip) return null;
  const at = frameInClip(clip, playhead);
  const ids = clips.map((c) => c.id);
  const param = clip.volume ?? { value: 0 };
  return (
    <>
      <section aria-label="เสียงของคลิป" className="mt-4 border-t border-line pt-3">
        <h3 className="mb-1 font-semibold">เสียงของคลิป{clips.length > 1 && ` (${clips.length} คลิป)`}</h3>
        <ParamRow
          clip={clip} at={at} slider
          binding={{
            key: "volume", label: "ระดับเสียง", name: "ระดับเสียงคลิป", unit: "dB", min: -60, max: 12, drag: 0.1, digits: 1, initial: 0, param,
            set: (value, frame) => ({ type: "setVolume", clips: ids, value, frame }),
            toggle: (frame) => ({ type: "toggleVolumeKeyframe", clips: ids, frame }),
            reset: () => ({ type: "resetVolume", clips: ids }),
          }}
        />
        <InterpolationField
          clip={clip} at={at}
          params={[{ param, setInterpolation: (frame, interpolation) => ({ type: "setVolumeInterpolation", clips: ids, frame, interpolation }) }]}
        />
      </section>
      <TransitionPanel clips={clips} project={project} sound />
    </>
  );
}
