import { type ReactNode, useState } from "react";
import { useEffectCatalog } from "../editor/EffectsPanel";
import { PresetList } from "../editor/EffectBrowser";
import { InterpolationField } from "../editor/ParamRow";
import type { EffectSpec } from "../generated/EffectSpec";
import type { ParamSpec } from "../generated/ParamSpec";
import { frameInClip } from "../keyframes";
import { fileName } from "../services/format";
import { actions, useApp } from "../stores/app";
import { type ColorTab, type Compare, color, useColor } from "../stores/color";
import { player, usePlayer } from "../stores/player";
import { isColorPreset, presets } from "../stores/presets";
import { CurveEditor } from "./CurveEditor";
import { ValueRow } from "./ValueRow";
import { Wheel } from "./Wheel";
import { FIRST_GRADE, type GradeTarget, clipToGrade, curveOf, gradesOf, isChanged, paramOf, resetAll } from "./grade";

const TABS: { id: ColorTab; label: string; title: string }[] = [
  { id: "basic", label: "พื้นฐาน", title: "แสง ความต่างสี และสมดุลแสงขาว" },
  { id: "wheels", label: "วงล้อ", title: "Lift, Gamma, Gain, Offset" },
  { id: "curves", label: "เส้นโค้ง", title: "RGB Curves" },
  { id: "hue", label: "ตามสี", title: "Hue vs Hue, Saturation, Luminance" },
  { id: "more", label: "สมดุล/ขอบ", title: "Color Balance และ Vignette" },
  { id: "presets", label: "Preset", title: "บันทึกและใช้ชุดสี" },
];
const COMPARES: { id: Compare; label: string; title: string }[] = [
  { id: "off", label: "หลังปรับ", title: "แสดงภาพที่ปรับสีแล้ว" },
  { id: "before", label: "ก่อนปรับ", title: "แสดงภาพก่อนปรับสี" },
  { id: "split", label: "แบ่งจอ", title: "ซ้ายก่อนปรับ ขวาหลังปรับ ลากเส้นแบ่งบนจอได้" },
];
const RGB_CURVES = [
  { name: "master", label: "RGB รวม", short: "RGB", stroke: "#e8eaed" },
  { name: "red", label: "แดง", short: "R", stroke: "#ff6b6b" },
  { name: "green", label: "เขียว", short: "G", stroke: "#5bd18b" },
  { name: "blue", label: "น้ำเงิน", short: "B", stroke: "#6ea8ff" },
];
const HUE_CURVES = [
  { name: "hueHue", label: "Hue vs Hue", hint: "เปลี่ยนสีหนึ่งเป็นอีกสี" },
  { name: "hueSaturation", label: "Hue vs Saturation", hint: "เพิ่มหรือลดความอิ่มเฉพาะสี" },
  { name: "hueLuminance", label: "Hue vs Luminance", hint: "ทำให้เฉพาะสีสว่างหรือมืดลง" },
];
const WHEELS = [
  { name: "lift", label: "Lift", hint: "ส่วนมืด" },
  { name: "gamma", label: "Gamma", hint: "ส่วนกลาง" },
  { name: "gain", label: "Gain", hint: "ส่วนสว่าง" },
  { name: "offset", label: "Offset", hint: "ทั้งภาพ" },
];
const LIGHT = ["exposure", "contrast", "brightness", "highlights", "shadows", "whites", "blacks"];
const TONE = ["temperature", "tint", "saturation"];
const RANGES = [
  { id: "Shadows", label: "ส่วนมืด" }, { id: "Midtones", label: "ส่วนกลาง" }, { id: "Highlights", label: "ส่วนสว่าง" },
];
const PRIMARIES = [
  { id: "Red", track: "linear-gradient(90deg,#1cc,#777,#e33)" },
  { id: "Green", track: "linear-gradient(90deg,#c3c,#777,#3b3)" },
  { id: "Blue", track: "linear-gradient(90deg,#cc2,#777,#44f)" },
];
const TRACKS: Record<string, string> = {
  temperature: "linear-gradient(90deg,#48f,#999,#fa3)",
  tint: "linear-gradient(90deg,#3b3,#999,#c3c)",
  saturation: "linear-gradient(90deg,#888,#a77,#e33)",
};
const VIGNETTE = ["vignetteAmount", "vignetteSize", "vignetteSoftness"];

/** แผงปรับสีของหน้า Color ปรับคลิปที่เลือก หรือคลิปใต้ Playhead ถ้าไม่ได้เลือก */
export function ColorPanel() {
  const project = useApp((s) => s.view?.project);
  const chosen = useApp((s) => s.clips);
  const frame = usePlayer((s) => s.frame);
  const picked = useColor((s) => s.node);
  const tab = useColor((s) => s.tab);
  const catalog = useEffectCatalog();
  if (!project || !catalog) return null;
  const clip = clipToGrade(project, chosen, frame);
  const spec = catalog.effects.find((e) => e.kind === "grade");
  if (!clip || !spec) {
    return (
      <aside aria-label="ปรับสี" className="h-full bg-panel p-4 text-sm text-muted">
        เลือกคลิปภาพบน Timeline หรือเลื่อน Playhead ไปบนคลิปภาพ เพื่อปรับสี
      </aside>
    );
  }
  const grades = gradesOf(clip);
  const other = grades.find((g) => g.id === picked);
  const node = other ?? grades[0];
  const target: GradeTarget = {
    clip, node, effect: other ? other.id : FIRST_GRADE, at: frameInClip(clip, frame), specs: specMap(spec, catalog.intensity),
  };
  const ids = project.tracks.filter((t) => t.kind === "visual").flatMap((t) => t.clips).filter((c) => chosen.has(c.id)).map((c) => c.id);
  const media = project.media.find((m) => m.id === clip.mediaId);
  return (
    <aside aria-label="ปรับสี" className="flex h-full flex-col bg-panel text-sm">
      <Header target={target} name={media ? fileName(media.path) : ""} count={grades.length} others={ids.filter((id) => id !== clip.id)} away={target.at !== frame} />
      <div role="tablist" aria-label="เครื่องมือสี" className="flex flex-wrap border-b border-line">
        {TABS.map((t) => (
          <button
            key={t.id} type="button" role="tab" aria-selected={tab === t.id} title={t.title}
            className={`h-9 flex-1 px-1.5 whitespace-nowrap ${tab === t.id ? "bg-raised text-ink" : "text-muted hover:text-ink"}`}
            onClick={() => color.setTab(t.id)}
          >
            {t.label}
          </button>
        ))}
      </div>
      <div className={`min-h-0 flex-1 overflow-auto p-3 ${node && !node.enabled ? "opacity-60" : ""}`} key={`${clip.id} ${tab}`}>
        <Tool tab={tab} target={target} ids={ids.length > 0 ? ids : [clip.id]} />
        {tab !== "presets" && node && (
          <InterpolationField
            clip={clip} at={target.at}
            params={[...target.specs.keys()].map((key) => ({
              param: paramOf(target, key),
              setInterpolation: (at, interpolation) => ({
                type: "setEffectInterpolation", clip: clip.id, effect: target.effect, key, frame: at, interpolation,
              }),
            }))}
          />
        )}
      </div>
    </aside>
  );
}

const specMap = (spec: EffectSpec, intensity: ParamSpec) => new Map([intensity, ...spec.params].map((p) => [p.key, p]));

function Header({ target, name, count, others, away }: {
  target: GradeTarget; name: string; count: number; others: string[]; away: boolean;
}) {
  const compare = useColor((s) => s.compare);
  const { clip, node, effect } = target;
  const changed = node !== undefined && ([...target.specs.keys()].some((k) => isChanged(target, k)) || Object.keys(node.curves ?? {}).length > 0);
  const button = "h-7 rounded-md bg-raised px-2 text-xs hover:text-accent disabled:opacity-40 disabled:hover:text-ink";
  return (
    <div className="grid gap-2 border-b border-line p-3">
      <div className="flex items-center gap-2">
        <h2 className="min-w-0 flex-1 truncate font-semibold" title={name}>{name}</h2>
        {count > 1 && (
          <select
            aria-label="ชุดสีที่ปรับ" title="คลิปนี้มี Color หลายชุด" value={node?.id} className="h-7 rounded-md bg-raised px-1 text-xs"
            onChange={(e) => color.pick(e.target.value)}
          >
            {gradesOf(clip).map((g, i) => <option key={g.id} value={g.id}>{`Color ชุดที่ ${i + 1}`}</option>)}
          </select>
        )}
      </div>
      {away && (
        <p className="text-xs text-muted">
          Playhead ไม่อยู่บนคลิปนี้ จอจึงไม่แสดงผล{" "}
          <button type="button" className="text-accent underline" onClick={() => player.seek(target.at)}>ไปที่คลิป</button>
        </p>
      )}
      <div role="radiogroup" aria-label="เทียบก่อนและหลัง" className="flex gap-1">
        {COMPARES.map((c) => (
          <button
            key={c.id} type="button" role="radio" aria-checked={compare === c.id} title={c.title}
            className={`h-7 flex-1 rounded-md px-1 text-xs whitespace-nowrap ${compare === c.id ? "bg-accent text-black" : "bg-raised"}`}
            onClick={() => color.setCompare(c.id)}
          >
            {c.label}
          </button>
        ))}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <label className="flex items-center gap-1.5 text-xs">
          <input
            type="checkbox" className="size-4 accent-accent" disabled={!node} checked={node?.enabled ?? true}
            onChange={(e) => void actions.editTimeline({ type: "setEffectEnabled", clip: clip.id, effect: node?.id ?? effect, enabled: e.target.checked })}
          />
          เปิดใช้สี
        </label>
        <button
          type="button" className={button} disabled={!changed} title="คืนค่าเริ่มต้นของทุกเครื่องมือสีในคลิปนี้"
          onClick={() => void actions.editTimeline({ type: "resetEffect", clip: clip.id, effect })}
        >
          รีเซ็ตสีทั้งหมด
        </button>
        {others.length > 0 && (
          <button
            type="button" className={button} disabled={!node} title="แทนสีของคลิปอื่นที่เลือกด้วยสีของคลิปนี้"
            onClick={() => node && void actions.editTimeline({ type: "applyGrade", clips: others, effects: [node] })}
          >
            {`ใช้สีนี้กับอีก ${others.length} คลิป`}
          </button>
        )}
      </div>
    </div>
  );
}

function Section({ title, hint, target, keys = [], curves = [], children }: {
  title: string; hint?: string; target: GradeTarget; keys?: string[]; curves?: string[]; children: ReactNode;
}) {
  const changed = keys.some((k) => isChanged(target, k)) || curves.some((c) => curveOf(target, c));
  return (
    <section aria-label={title} className="mb-4">
      <div className="mb-1 flex items-center justify-between gap-2">
        <h3 className="font-semibold">{title}{hint && <span className="ml-2 text-xs font-normal text-muted">{hint}</span>}</h3>
        <button
          type="button" disabled={!changed} aria-label={`รีเซ็ต ${title}`}
          className="shrink-0 text-xs text-muted hover:text-ink disabled:opacity-30" onClick={() => resetAll(target, keys, curves)}
        >
          รีเซ็ต
        </button>
      </div>
      {children}
    </section>
  );
}

function Tool({ tab, target, ids }: { tab: ColorTab; target: GradeTarget; ids: string[] }) {
  const rows = (keys: string[]) => keys.map((k) => <ValueRow key={k} target={target} name={k} track={TRACKS[k]} />);
  switch (tab) {
    case "basic":
      return (
        <>
          <Section title="แสง" target={target} keys={LIGHT}>{rows(LIGHT)}</Section>
          <Section title="สี" target={target} keys={TONE}>{rows(TONE)}</Section>
          <Section title="ผลรวม" target={target} keys={["intensity"]}>{rows(["intensity"])}</Section>
        </>
      );
    case "wheels":
      return (
        <Section title="วงล้อสี" target={target} keys={WHEELS.flatMap((w) => ["X", "Y", "Master"].map((k) => w.name + k))}>
          <div className="grid grid-cols-[repeat(auto-fit,minmax(11rem,1fr))] gap-2">
            {WHEELS.map((w) => <Wheel key={w.name} target={target} {...w} />)}
          </div>
        </Section>
      );
    case "curves":
      return <RgbCurves target={target} />;
    case "hue":
      return (
        <>
          <p className="mb-3 text-xs text-muted">ลากจุดที่ตรงกับสีบนแกนนอน กลางเส้นคือไม่เปลี่ยน สีเทาไม่ได้รับผล</p>
          {HUE_CURVES.map((c) => (
            <Section key={c.name} title={c.label} hint={c.hint} target={target} curves={[c.name]}>
              <CurveEditor target={target} name={c.name} label={c.label} stroke="#e8eaed" hue />
            </Section>
          ))}
        </>
      );
    case "more":
      return (
        <>
          {RANGES.map((r) => (
            <Section key={r.id} title={`สมดุลสี: ${r.label}`} target={target} keys={PRIMARIES.map((p) => `balance${r.id}${p.id}`)}>
              {PRIMARIES.map((p) => {
                const key = `balance${r.id}${p.id}`;
                return <ValueRow key={key} target={target} name={key} full={`${target.specs.get(key)?.label} ${r.label}`} track={p.track} />;
              })}
            </Section>
          ))}
          <Section title="ขอบมืด (Vignette)" target={target} keys={VIGNETTE}>{rows(VIGNETTE)}</Section>
        </>
      );
    case "presets":
      return (
        <PresetList
          only={isColorPreset} savable={target.node !== undefined}
          saveHint={target.node ? "เก็บค่าสีของคลิปนี้" : "ปรับสีคลิปนี้ก่อน จึงบันทึกได้"}
          onSave={() => presets.ask({ type: "save", clip: target.clip.id, name: "สีใหม่", colorOnly: true })}
          empty="ยังไม่มี Preset สี ปรับสีคลิปแล้วกด “บันทึกจากคลิปนี้” หรือนำเข้าไฟล์ .vefx"
          ids={ids} onApply={(preset) => void presets.applyColor(preset, ids)}
        >
          <p className="mt-3 text-xs text-muted">{`คลิก Preset เพื่อแทนสีของ ${ids.length} คลิป Effect อื่นคงเดิม`}</p>
        </PresetList>
      );
  }
}

function RgbCurves({ target }: { target: GradeTarget }) {
  const [channel, setChannel] = useState("master");
  const curve = RGB_CURVES.find((c) => c.name === channel);
  if (!curve) return null;
  return (
    <Section title="เส้นโค้ง RGB" target={target} curves={RGB_CURVES.map((c) => c.name)}>
      <div className="mb-2 flex items-center gap-1">
        <div role="radiogroup" aria-label="ช่องสีของเส้นโค้ง" className="flex flex-1 gap-1">
          {RGB_CURVES.map((c) => (
            <button
              key={c.name} type="button" role="radio" aria-checked={channel === c.name} aria-label={c.label} title={c.label}
              className={`h-7 min-w-10 rounded-md px-2 text-xs ${channel === c.name ? "bg-raised ring-1 ring-current" : "bg-raised/50"}`}
              style={{ color: c.stroke }} onClick={() => setChannel(c.name)}
            >
              {c.short}{curveOf(target, c.name) ? " •" : ""}
            </button>
          ))}
        </div>
        <button
          type="button" disabled={!curveOf(target, channel)} aria-label={`รีเซ็ตเส้น ${curve.label}`}
          className="text-xs text-muted hover:text-ink disabled:opacity-30" onClick={() => resetAll(target, [], [channel])}
        >
          รีเซ็ตเส้นนี้
        </button>
      </div>
      <CurveEditor key={channel} target={target} name={channel} label={`เส้นโค้ง ${curve.label}`} stroke={curve.stroke} />
      <p className="mt-1 text-xs text-muted">คลิกที่ว่างเพื่อเพิ่มจุด ลากเพื่อปรับ ดับเบิลคลิกที่จุดเพื่อลบ เส้นโค้งไม่มี Keyframe</p>
    </Section>
  );
}
