import { type ReactNode, useEffect, useRef, useState } from "react";
import type { TimelineCommand } from "../generated/TimelineCommand";
import type { Track } from "../generated/Track";
import { Slider } from "../editor/ParamRow";
import { actions, useApp } from "../stores/app";
import { FLOOR, MASTER, clearPeak, fraction, showMeter } from "./meters";
import { type Bus, audio, useBus } from "./store";

type Mix = Omit<Extract<TimelineCommand, { type: "setMix" }>, "type" | "track">;

export const signed = (value: number, digits = 1) => `${value > 0 ? "+" : ""}${value.toFixed(digits)}`;

/** ช่องของทุก track เสียงและ Master เรียงจากซ้ายไปขวา */
export function Mixer() {
  const project = useApp((s) => s.view?.project);
  const chosen = useBus();
  if (!project) return null;
  const tracks = project.tracks.filter((t) => t.kind === "audio");
  const solo = tracks.some((t) => t.solo);
  return (
    <section aria-label="Mixer" className="flex h-full min-w-0 bg-base-bg text-xs">
      <div className="flex min-w-0 flex-1 overflow-x-auto">
        {tracks.map((t) => (
          <Strip
            key={t.id} selected={chosen?.id === t.id} silent={t.muted || (solo && !t.solo)}
            bus={{ id: t.id, name: t.name, gainDb: t.gainDb, filters: t.filters, locked: t.locked, track: t }}
          />
        ))}
      </div>
      <div className="flex shrink-0 border-l-2 border-line">
        <Strip selected={chosen?.id === null} silent={false} bus={{ id: null, name: "Master", ...project.master, locked: false, track: null }} />
      </div>
    </section>
  );
}

function Strip({ bus, selected, silent }: { bus: Bus; selected: boolean; silent: boolean }) {
  const { track, name } = bus;
  const mix = (change: Mix): TimelineCommand => ({ type: "setMix", track: bus.id, ...change });
  const active = bus.filters.filter((f) => f.enabled).length;
  return (
    <div
      role="group" aria-label={`ช่อง ${name}`}
      className={`flex w-28 shrink-0 flex-col gap-1.5 border-r border-line p-2 ${selected ? "bg-raised/60" : "bg-panel"}`}
    >
      <button
        type="button" aria-pressed={selected} title={`เลือก ${name} เพื่อปรับ Filter`}
        className={`truncate rounded px-1 py-0.5 text-left font-semibold hover:text-accent ${selected ? "text-accent" : ""}`}
        onClick={() => audio.choose(bus.id)}
      >
        {name}
      </button>
      <button
        type="button" className="rounded bg-raised px-1 py-0.5 text-left text-muted hover:text-ink" title={`ปรับ Filter ของ ${name}`}
        aria-label={`Filter ของ ${name}`} onClick={() => audio.choose(bus.id)}
      >
        {bus.filters.length === 0 ? "ไม่มี Filter" : active === bus.filters.length ? `${active} Filter` : `${active}/${bus.filters.length} Filter`}
      </button>
      {track && (
        <>
          <Knob
            label="Gain" name={`Gain ของ ${name}`} title="ความดังก่อนเข้า Filter ใช้ปรับเสียงที่อัดมาเบาหรือดังเกินไป"
            value={track.inputDb} min={-30} max={30} step={0.5} disabled={bus.locked} text={signed} command={(v) => mix({ inputDb: v })}
          />
          <Knob
            label="Pan" name={`Pan ของ ${name}`} title="ซ้ายหรือขวา" value={track.pan} min={-100} max={100} step={1} disabled={bus.locked}
            text={(v) => (v === 0 ? "กลาง" : `${v < 0 ? "ซ้าย" : "ขวา"} ${Math.abs(v)}`)} command={(v) => mix({ pan: v })}
          />
        </>
      )}
      <div className="flex min-h-24 flex-1 justify-center gap-2">
        <Slider
          vertical value={bus.gainDb} min={-60} max={12} step={0.5} disabled={bus.locked} label={`Volume ของ ${name}`}
          valueText={`${signed(bus.gainDb)} dB`} track={undefined} command={(v) => mix({ gainDb: v })}
          onReset={() => bus.gainDb !== 0 && void actions.editTimeline(mix({ gainDb: 0 }))}
        />
        <MeterView id={bus.id ?? MASTER} name={name} dimmed={silent} />
      </div>
      <NumberBox
        label={`Volume ของ ${name} (dB)`} value={bus.gainDb} min={-60} max={12} disabled={bus.locked}
        onCommit={(gainDb) => void actions.editTimeline(mix({ gainDb }))}
      />
      {track && <MuteSolo track={track} />}
    </div>
  );
}

function MuteSolo({ track }: { track: Track }) {
  const set = (change: { muted?: boolean; solo?: boolean }) => void actions.editTimeline({ type: "setTrack", track: track.id, ...change });
  return (
    <div className="grid grid-cols-2 gap-1">
      <Switch label={`Mute ${track.name}`} title="ปิดเสียง track นี้" pressed={track.muted} onClick={() => set({ muted: !track.muted })}>M</Switch>
      <Switch label={`Solo ${track.name}`} title="ฟังเฉพาะ track ที่กด Solo" pressed={track.solo} onClick={() => set({ solo: !track.solo })}>S</Switch>
    </div>
  );
}

function Switch(props: { label: string; title: string; pressed: boolean; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button" aria-label={props.label} aria-pressed={props.pressed} title={props.title} onClick={props.onClick}
      className={`h-7 rounded font-semibold ${props.pressed ? "bg-accent text-base-bg" : "bg-raised text-muted hover:text-ink"}`}
    >
      {props.children}
    </button>
  );
}

function Knob(props: {
  label: string; name: string; title: string; value: number; min: number; max: number; step: number; disabled: boolean;
  text: (value: number) => string; command: (value: number) => TimelineCommand;
}) {
  return (
    <div title={props.title}>
      <div className="mb-1 flex justify-between"><span className="text-muted">{props.label}</span><span className="tabular-nums">{props.text(props.value)}</span></div>
      <Slider
        value={props.value} min={props.min} max={props.max} step={props.step} disabled={props.disabled} label={props.name} track={undefined}
        valueText={props.text(props.value)} command={props.command}
        onReset={() => props.value !== 0 && void actions.editTimeline(props.command(0))}
      />
    </div>
  );
}

/** ช่องพิมพ์ตัวเลข ส่งค่าเมื่อกด Enter หรือออกจากช่อง */
function NumberBox(props: { label: string; value: number; min: number; max: number; disabled: boolean; onCommit: (value: number) => void }) {
  const shown = props.value.toFixed(1);
  const [text, setText] = useState(shown);
  useEffect(() => setText(shown), [shown]);
  const commit = () => {
    const value = Math.min(props.max, Math.max(props.min, Number(text)));
    if (text.trim() === "" || !Number.isFinite(value) || value.toFixed(1) === shown) setText(shown);
    else props.onCommit(value);
  };
  return (
    <input
      type="number" step={0.5} min={props.min} max={props.max} value={text} aria-label={props.label} disabled={props.disabled}
      className="h-7 w-full rounded-md bg-raised px-1.5 text-center tabular-nums disabled:opacity-40"
      onChange={(e) => setText(e.target.value)} onBlur={commit}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") commit();
        if (e.key === "Escape") setText(shown);
      }}
    />
  );
}

const MARKS = [0, -6, -12, -24, -48];

/** แถบซ้ายและขวา ขีดยอดที่ค้างไว้ และยอดสูงสุดตั้งแต่เริ่มเล่น สีแดงคือเสียงแตก คลิกเพื่อล้าง */
function MeterView({ id, name, dimmed }: { id: string; name: string; dimmed: boolean }) {
  const box = useRef<HTMLDivElement>(null);
  const peak = useRef<HTMLButtonElement>(null);
  useEffect(
    () =>
      showMeter(id, (meter) => {
        box.current?.querySelectorAll<HTMLElement>("[data-side]").forEach((side, i) => {
          const [cover, mark] = [side.children[0] as HTMLElement, side.children[1] as HTMLElement];
          const level = meter.level[i as 0 | 1];
          const held = meter.held[i as 0 | 1];
          side.dataset.db = level.toFixed(1);
          cover.style.height = `${100 - fraction(level) * 100}%`;
          mark.style.bottom = `${fraction(held) * 100}%`;
          mark.style.opacity = held > FLOOR ? "1" : "0";
        });
        const text = peak.current;
        if (!text) return;
        const label = Number.isFinite(meter.peak) ? signed(meter.peak) : "–";
        if (text.textContent !== label) text.textContent = label;
        // ยอดเต็มที่พอดียังไม่แตก
        text.dataset.clipped = String(meter.peak > 0.001);
      }),
    [id],
  );
  return (
    <div className={`flex flex-col items-center gap-1 ${dimmed ? "opacity-40" : ""}`}>
      <button
        ref={peak} type="button" aria-label={`Peak ของ ${name}`} title="ยอดสูงสุดตั้งแต่เริ่มเล่น (dB) สีแดงคือเกิน 0 dB เสียงจะแตก คลิกเพื่อล้าง"
        className="w-11 rounded bg-raised text-center tabular-nums data-[clipped=true]:bg-bad data-[clipped=true]:text-base-bg"
        onClick={() => clearPeak(id)}
      />
      <div ref={box} role="img" aria-label={`มาตรวัดเสียงของ ${name}`} className="relative flex min-h-0 flex-1 gap-0.5 pr-5">
        {[0, 1].map((side) => (
          <div key={side} data-side={side} className="meter relative w-2 overflow-hidden rounded-sm">
            <div className="absolute inset-x-0 top-0 h-full bg-base-bg/85" />
            <div className="absolute inset-x-0 h-0.5 bg-ink opacity-0" />
          </div>
        ))}
        {MARKS.map((db) => (
          <span key={db} aria-hidden className="absolute right-0 translate-y-1/2 text-[9px] text-muted tabular-nums" style={{ bottom: `${fraction(db) * 100}%` }}>
            {db}
          </span>
        ))}
      </div>
    </div>
  );
}
