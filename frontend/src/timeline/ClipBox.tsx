import { Type } from "lucide-react";
import { memo, type MouseEvent, type PointerEvent } from "react";
import { Picture } from "../editor/MediaBrowser";
import type { Clip } from "../generated/Clip";
import type { Project } from "../generated/Project";
import type { TrackKind } from "../generated/TrackKind";
import { keyframeFrames } from "../keyframes";
import { TICKS_PER_SECOND } from "../services/format";
import { player } from "../stores/player";
import { useApp } from "../stores/app";
import { clipEnd, clipName } from "./geometry";
import { soundName, soundsOf } from "./sounds";
import { Waveform } from "./Waveform";

const COLOR = { visual: "bg-clip-visual", audio: "bg-clip-audio" };
/** แคบกว่านี้ไม่มีที่ให้ภาพและชื่อ */
const LABEL_WIDTH = 28;
const PICTURE_WIDTH = 120;

/** แคบกว่านี้วาดเป็นกล่องเปล่า เมื่อเห็นทั้ง Timeline จะมีคลิปเล็ก ๆ หลายร้อยคลิป */
const PLAIN_WIDTH = 8;
const WAVE_WIDTH = 16;

export const ClipBox = memo(function ClipBox({ clip, kind, project, scale, from, to, selected, dimmed, locked, drag, ...events }: {
  clip: Clip;
  kind: TrackKind;
  project: Project;
  scale: number;
  /** ช่วงของ Timeline ที่เห็นบนจอ เป็นเฟรม */
  from: number;
  to: number;
  selected: boolean;
  /** อยู่ใน track ที่ซ่อนหรือปิดเสียง */
  dimmed: boolean;
  /** อยู่ใน track ที่ล็อก จึงเลือกและลากไม่ได้ */
  locked: boolean;
  drag: { mode: "move" | "start" | "end"; to: number; dy: number } | null;
  onPointerDown: (e: PointerEvent<HTMLElement>) => void;
  onPointerMove: (e: PointerEvent<HTMLElement>) => void;
  onPointerUp: () => void;
  onPointerCancel: () => void;
  onContextMenu: (e: MouseEvent) => void;
}) {
  const media = project.media.find((m) => m.id === clip.mediaId);
  const { text } = clip;
  const missing = useApp((s) => (text ? s.missingFonts.has(text.font) : s.missing.has(clip.mediaId)));
  let start = clip.start;
  let end = clipEnd(clip);
  if (drag?.mode === "move") [start, end] = [drag.to, drag.to + clip.duration];
  // Rust จำกัดตามความยาวไฟล์และคลิปข้างเคียงอีกครั้งเมื่อปล่อย
  if (drag?.mode === "start") start = Math.min(drag.to, end - 1);
  if (drag?.mode === "end") end = Math.max(drag.to, start + 1);
  const width = (end - start) * scale;
  const several = kind === "audio" && media && soundsOf(media).length > 1;
  const name = several ? `${soundName(media, clip.sound ?? 0)} – ${clipName(project, clip)}` : clipName(project, clip);
  const title = missing ? `${name} (${text ? `ไม่พบฟอนต์ ${text.font}` : "ไม่พบไฟล์"})` : name;
  const { num, den } = project.settings.frameRate;
  // เวลาในไฟล์ต้นฉบับต่อหนึ่งเฟรมบน Timeline
  const secondsPerFrame = (den / num) * (clip.speed / 100);
  const shownFrom = Math.max(start, from);
  const shownTo = Math.min(end, to);
  // ลากขอบซ้ายคือเริ่มใช้ต้นฉบับช้าลงหรือเร็วขึ้น ส่วนการย้ายไม่เปลี่ยนเนื้อหา
  const trimmed = drag?.mode === "start" ? start - clip.start : 0;
  const source = clip.sourceIn / TICKS_PER_SECOND + (trimmed + shownFrom - start) * secondsPerFrame;

  const box = {
    ...events,
    role: "option",
    "aria-selected": selected,
    "data-id": clip.id,
    "data-start": clip.start,
    "data-end": clipEnd(clip),
    title,
    style: { left: start * scale, width: Math.max(width, 2), transform: drag?.dy ? `translateY(${drag.dy}px)` : undefined },
  };
  const color = text ? "bg-title-clip" : COLOR[kind];
  const look = `absolute inset-y-0.5 rounded ${color} ${dimmed ? "opacity-40" : ""} ${locked ? "pointer-events-none saturate-50" : ""}`;
  if (width < PLAIN_WIDTH) {
    return <div {...box} className={`${look} ${selected ? "bg-accent" : ""} ${drag ? "z-10 opacity-75" : ""}`} />;
  }

  return (
    <div
      {...events}
      role="option" aria-selected={selected} data-id={clip.id} data-start={clip.start} data-end={clipEnd(clip)}
      title={title}
      style={{ left: start * scale, width: Math.max(width, 2), transform: drag?.dy ? `translateY(${drag.dy}px)` : undefined }}
      className={`absolute inset-y-0.5 flex items-center overflow-hidden rounded text-xs outline-2 -outline-offset-2 ${color} ${selected ? "outline-accent" : "outline-black/40"} ${drag ? "z-10 opacity-75" : ""} ${dimmed ? "opacity-40" : ""} ${locked ? "pointer-events-none saturate-50" : ""}`}
    >
      {media && kind === "visual" && width > PICTURE_WIDTH && (
        <Picture media={media} className="pointer-events-none ml-2 aspect-video h-4/5 shrink-0" />
      )}
      {media && kind === "audio" && !missing && shownTo > shownFrom && width >= WAVE_WIDTH && (
        <Waveform
          media={media} sound={clip.sound ?? 0} left={(shownFrom - start) * scale} width={(shownTo - shownFrom) * scale}
          from={source} secondsPerPixel={secondsPerFrame / scale}
        />
      )}
      {text && width > LABEL_WIDTH && <Type size={14} aria-hidden className="pointer-events-none ml-2 shrink-0" />}
      {width > LABEL_WIDTH && (
        <span className={`pointer-events-none relative truncate px-2 ${missing ? "text-bad" : ""}`}>{name}</span>
      )}
      {clip.speed !== 100 && width > LABEL_WIDTH && (
        <span data-testid="clip-speed" className="pointer-events-none relative mr-2 ml-auto shrink-0 rounded bg-black/50 px-1 tabular-nums">
          {clip.speed}%
        </span>
      )}
      {width > LABEL_WIDTH && (
        <KeyframeMarks clip={clip} start={start} scale={scale} />
      )}
      {width > 12 && (
        <>
          <span data-edge="start" className="absolute inset-y-0 left-0 w-1.5 cursor-ew-resize hover:bg-ink/60" />
          <span data-edge="end" className="absolute inset-y-0 right-0 w-1.5 cursor-ew-resize hover:bg-ink/60" />
        </>
      )}
    </div>
  );
});

/** Keyframe ของทุกค่าในคลิป คลิกเพื่อย้าย Playhead ไปที่นั่น */
function KeyframeMarks({ clip, start, scale }: { clip: Clip; start: number; scale: number }) {
  const frames = keyframeFrames(clip);
  if (frames.length === 0) return null;
  return (
    <div aria-label="Keyframe" className="pointer-events-none absolute inset-x-0 bottom-0 h-2.5">
      {frames.map((f) => (
        <button
          key={f} type="button" data-keyframe={f} aria-label={`ไปที่ Keyframe`} title="ไปที่ Keyframe นี้"
          style={{ left: (f - start) * scale }}
          className="pointer-events-auto absolute bottom-0.5 size-2 -translate-x-1/2 rotate-45 border border-black/60 bg-accent"
          onPointerDown={(e) => {
            e.stopPropagation();
            player.seek(f);
          }}
        />
      ))}
    </div>
  );
}
