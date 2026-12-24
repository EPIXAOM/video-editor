import { Eye, EyeOff, Lock, LockOpen } from "lucide-react";
import type { MouseEvent, PointerEvent, ReactNode } from "react";
import { Slider } from "../editor/ParamRow";
import type { TimelineCommand } from "../generated/TimelineCommand";
import type { Track } from "../generated/Track";
import { actions } from "../stores/app";
import { setTrackHeight, useTimeline } from "../stores/timeline";

type Change = Omit<Extract<TimelineCommand, { type: "setTrack" }>, "type" | "track">;

export function TrackHeader({ track, height, onContextMenu }: {
  track: Track;
  height: number;
  onContextMenu: (e: MouseEvent) => void;
}) {
  const editing = useTimeline((s) => s.editingTrack === track.id);
  const set = (change: Change) => void actions.editTimeline({ type: "setTrack", track: track.id, ...change });
  const { name } = track;

  return (
    <div
      role="group" aria-label={`หัว ${name}`} data-track-header={track.id} style={{ height }} onContextMenu={onContextMenu}
      className="relative flex flex-col justify-center gap-1 border-b border-line px-2"
    >
      <div className="flex items-center gap-0.5">
        {editing ? <NameInput track={track} /> : (
          <span
            className={`min-w-0 flex-1 truncate ${track.locked ? "text-muted" : ""}`} title={`${name} (ดับเบิลคลิกเพื่อเปลี่ยนชื่อ)`}
            onDoubleClick={() => useTimeline.setState({ editingTrack: track.id })}
          >
            {name}
          </span>
        )}
        <Toggle label={`ล็อก ${name}`} pressed={track.locked} onClick={() => set({ locked: !track.locked })}>
          {track.locked ? <Lock size={14} aria-hidden /> : <LockOpen size={14} aria-hidden />}
        </Toggle>
        {track.kind === "visual" ? (
          <Toggle label={`ซ่อน ${name}`} pressed={track.hidden} onClick={() => set({ hidden: !track.hidden })}>
            {track.hidden ? <EyeOff size={14} aria-hidden /> : <Eye size={14} aria-hidden />}
          </Toggle>
        ) : (
          <>
            <Toggle label={`ปิดเสียง ${name}`} pressed={track.muted} onClick={() => set({ muted: !track.muted })}>M</Toggle>
            <Toggle label={`Solo ${name}`} pressed={track.solo} onClick={() => set({ solo: !track.solo })}>S</Toggle>
          </>
        )}
      </div>
      {track.kind === "audio" && height >= 44 && <Volume track={track} />}
      <span
        aria-hidden className="absolute inset-x-0 -bottom-0.5 z-10 h-1.5 cursor-ns-resize hover:bg-accent/60"
        onPointerDown={(e) => resize(e, track.id, height)}
      />
    </div>
  );
}

function Toggle({ label, pressed, onClick, children }: {
  label: string;
  pressed: boolean;
  onClick: () => void;
  children: ReactNode;
}) {
  return (
    <button
      type="button" aria-label={label} aria-pressed={pressed} title={label} onClick={onClick}
      className={`inline-flex h-6 w-6 shrink-0 items-center justify-center rounded text-[11px] font-semibold hover:bg-raised ${pressed ? "bg-accent text-base-bg" : "text-muted"}`}
    >
      {children}
    </button>
  );
}

function NameInput({ track }: { track: Track }) {
  const done = () => useTimeline.setState({ editingTrack: null });
  const save = (value: string) => {
    done();
    if (value.trim() !== track.name) void actions.editTimeline({ type: "renameTrack", track: track.id, name: value });
  };
  return (
    <input
      aria-label={`ชื่อใหม่ของ ${track.name}`} defaultValue={track.name} maxLength={40} autoFocus
      onFocus={(e) => e.currentTarget.select()}
      onBlur={(e) => save(e.currentTarget.value)}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") e.currentTarget.blur();
        if (e.key === "Escape") {
          e.currentTarget.value = track.name;
          e.currentTarget.blur();
        }
      }}
      className="h-6 min-w-0 flex-1 rounded border border-accent bg-base-bg px-1 text-xs"
    />
  );
}

function Volume({ track }: { track: Track }) {
  const value = track.gainDb;
  const text = `${value > 0 ? "+" : ""}${value.toFixed(1)} dB`;
  const command = (gainDb: number) => ({ type: "setTrack", track: track.id, gainDb }) as const;
  return (
    <div className="flex items-center gap-1 text-[11px] text-muted">
      <Slider
        value={value} min={-60} max={12} step={0.5} label={`ระดับเสียง ${track.name}`} valueText={text} disabled={track.locked} track={undefined}
        command={command} onReset={() => value !== 0 && void actions.editTimeline(command(0))}
      />
      <span className="w-14 shrink-0 text-right tabular-nums">{text}</span>
    </div>
  );
}

function resize(e: PointerEvent<HTMLElement>, id: string, height: number) {
  if (e.button !== 0) return;
  e.preventDefault();
  const startY = e.clientY;
  const stop = new AbortController();
  addEventListener("pointermove", (move) => setTrackHeight(id, height + move.clientY - startY), { signal: stop.signal });
  addEventListener("pointerup", () => stop.abort(), { signal: stop.signal });
}
