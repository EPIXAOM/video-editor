import { CopyPlus, Download, Pencil, Save, Trash2, Upload } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { Button } from "../components/Button";
import { Modal } from "../components/Modal";
import { TimecodeField } from "../components/TimecodeField";
import { KeyButton } from "../editor/ParamRow";
import type { ExportField } from "../generated/ExportField";
import type { ExportFinished } from "../generated/ExportFinished";
import type { ExportPhase } from "../generated/ExportPhase";
import type { ExportPlan } from "../generated/ExportPlan";
import type { ExportProgress } from "../generated/ExportProgress";
import type { Project } from "../generated/Project";
import { fileName, formatSize } from "../services/format";
import { useApp } from "../stores/app";
import { OWN_RANGE, WHOLE, exporter, useExport } from "../stores/export";
import { timelineEnd, usePlayer } from "../stores/player";
import { formatTimecode, markerName } from "../timeline/geometry";
import { formatBitrate, formatRemaining, optionKey, presetKey } from "./options";

const FIELD = "mt-1 h-9 w-full rounded-md border border-line bg-base-bg px-3 text-sm disabled:opacity-50";
/** ค่าที่ใช้บ่อย ที่เหลืออยู่ใน "ตั้งค่าละเอียด" */
const MAIN = ["container", "codec", "shortSide", "frameRate", "quality", "backend"];
const PHASE: Record<ExportPhase, string> = {
  preparing: "กำลังเตรียม",
  audio: "กำลังทำเสียง",
  video: "กำลังทำภาพ",
  verifying: "กำลังตรวจไฟล์ที่ได้",
};

export function ExportDialog() {
  const step = useExport((s) => s.step);
  const project = useApp((s) => s.view?.project);
  if (step.name === "closed" || !project) return null;
  const title = { settings: "ส่งออก", running: "กำลังส่งออก", done: "ส่งออกเสร็จแล้ว" }[step.name];
  return (
    <Modal title={title} onClose={exporter.close}>
      <Problem />
      {step.name === "settings" && <SettingsForm project={project} />}
      {step.name === "running" && (
        <Running project={project} progress={step.progress} cancelling={step.cancelling} soundOnly={step.soundOnly} />
      )}
      {step.name === "done" && <Done result={step.result} soundOnly={step.soundOnly} />}
    </Modal>
  );
}

function Problem() {
  const error = useExport((s) => s.error);
  const notice = useExport((s) => s.notice);
  // ไม่สลับให้เอง ผู้ใช้เป็นคนตัดสินใจ
  const offerCpu = useExport((s) => s.error?.code === "EXPORT_ENCODER" && s.plan?.options.backend !== "software");
  if (!error) return notice && <p role="status" className="mt-2 text-sm text-muted">{notice}</p>;
  return (
    <div role="alert" className="mt-4 rounded-md border border-bad bg-bad/10 p-3 text-sm">
      <p className="font-semibold break-words">{error.message}</p>
      <p>{error.hint}</p>
      <details className="mt-1 text-muted">
        <summary>รายละเอียดทางเทคนิค ({error.code})</summary>
        <pre className="mt-1 max-h-32 overflow-auto whitespace-pre-wrap select-text">{error.detail}</pre>
      </details>
      {offerCpu && (
        <Button className="mt-2" onClick={() => exporter.change({ backend: "software" })}>เปลี่ยนไปใช้ CPU</Button>
      )}
    </div>
  );
}

function SettingsForm({ project }: { project: Project }) {
  const plan = useExport((s) => s.plan);
  const checked = useExport((s) => s.checked);
  const detailed = useExport((s) => s.detailed);
  const missingFonts = useApp((s) => s.missingFonts);
  const length = useLength();
  const [picking, setPicking] = useState(false);
  if (!plan) return <p role="status" className="mt-4 text-sm text-muted">กำลังเตรียม</p>;
  const fields = (main: boolean) => plan.fields.filter((f) => MAIN.includes(f.key) === main);
  // ไฟล์เสียงไม่ใช้ตัวเข้ารหัสภาพ จึงไม่ต้องรอตรวจเครื่อง
  const ready = plan.soundOnly || (checked && plan.encoder !== null);
  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        setPicking(true);
        void exporter.start().finally(() => setPicking(false));
      }}
    >
      <PresetBar />
      <RangeFields project={project} />
      <div className="grid grid-cols-2 gap-x-3">
        {fields(true).map((f) => <Choices key={f.key} field={f} />)}
        {!plan.soundOnly && plan.options.quality === "custom" && <Bitrate plan={plan} />}
      </div>
      {plan.soundOnly ? (
        <div className="grid grid-cols-2 gap-x-3">{fields(false).map((f) => <Choices key={f.key} field={f} />)}</div>
      ) : <details className="mt-4 text-sm" open={detailed} onToggle={(e) => useExport.setState({ detailed: e.currentTarget.open })}>
        <summary className="cursor-pointer text-muted hover:text-ink">ตั้งค่าละเอียด</summary>
        <div className="grid grid-cols-2 gap-x-3">
          {fields(false).map((f) => <Choices key={f.key} field={f} />)}
        </div>
      </details>}
      {plan.warnings.map((text) => <p key={text} className="mt-2 text-sm text-muted">{text}</p>)}
      {missingFonts.size > 0 && !plan.soundOnly && (
        <p role="alert" className="mt-2 text-sm text-bad">
          {`ไม่พบฟอนต์ ${[...missingFonts].join(", ")} ในเครื่องนี้ ข้อความที่ใช้จะส่งออกด้วย Leelawadee UI แทน`}
        </p>
      )}
      {/* อยู่ล่างหน้าต่างเสมอ แม้เปิดค่าทั้งหมดจนต้องเลื่อน */}
      <div className="sticky -bottom-6 -mx-6 mt-4 -mb-6 border-t border-line bg-panel px-6 py-4">
        {plan.adjusted.length > 0 && (
          <ul aria-label="ค่าที่เปลี่ยนให้" className="mb-3 rounded-md border border-accent/60 p-3 text-sm">
            {plan.adjusted.map((text) => <li key={text}>{text}</li>)}
          </ul>
        )}
        <p className="text-sm text-muted">
          {[
            plan.soundOnly ? "เฉพาะเสียง" : `${plan.width}×${plan.height}`, `ความยาว ${formatTimecode(length, project.settings.frameRate)}`,
            !plan.soundOnly && `ภาพ ${formatBitrate(plan.bitrate)}`, `ขนาดไฟล์ประมาณ ${formatSize(plan.bytes)}`,
          ].filter(Boolean).join(" · ")}
        </p>
        <div className="mt-3 flex justify-end gap-2">
          <Button variant="quiet" onClick={exporter.close}>ปิด</Button>
          <Button type="submit" variant="primary" disabled={!ready || picking}>เลือกที่บันทึกแล้วส่งออก</Button>
        </div>
      </div>
    </form>
  );
}

/** ความยาวที่จะส่งออกเป็นเฟรมของโปรเจกต์ */
function useLength(): number {
  const range = useExport((s) => s.range);
  const end = timelineEnd();
  return range ? Math.max(0, Math.min(range.end, end) - range.start) : end;
}

/** ทั้ง Timeline ช่วงของ Marker หรือเวลาที่พิมพ์เอง */
function RangeFields({ project }: { project: Project }) {
  const range = useExport((s) => s.range);
  const chosen = useExport((s) => s.rangeOf);
  const playhead = usePlayer((s) => s.frame);
  const rate = project.settings.frameRate;
  const end = timelineEnd();
  const all = project.markers ?? [];
  const ranges = all.filter((m) => m.length > 0);
  const { start, end: stop } = range ?? { start: 0, end };
  const own = (from: number, to: number) => exporter.setRange(OWN_RANGE, { start: from, end: Math.min(to, end) });
  const small = "h-9 px-2 text-xs";
  return (
    <fieldset className="mt-4 text-sm">
      <label>
        ช่วง
        <select
          aria-label="ช่วง" value={chosen} className={FIELD}
          onChange={(e) => {
            const marker = ranges.find((m) => m.id === e.target.value);
            if (marker) exporter.setRange(marker.id, { start: marker.start, end: marker.start + marker.length });
            else if (e.target.value === OWN_RANGE) own(start, stop);
            else exporter.setRange(WHOLE, null);
          }}
        >
          <option value={WHOLE}>ทั้ง Timeline</option>
          {ranges.length > 0 && (
            <optgroup label="ช่วงที่ Marker ไว้">
              {ranges.map((m) => (
                <option key={m.id} value={m.id} disabled={m.start >= end}>
                  {`${markerName(m, all)} · ${formatTimecode(m.start, rate)} ถึง ${formatTimecode(m.start + m.length, rate)}`}
                </option>
              ))}
            </optgroup>
          )}
          <option value={OWN_RANGE}>กำหนดเวลาเอง</option>
        </select>
      </label>
      {chosen === OWN_RANGE && (
        <div className="mt-2 flex flex-wrap items-center gap-2">
          <TimecodeField value={start} rate={rate} label="เริ่มส่งออกที่" className="h-9 w-28" onCommit={(f) => f < stop && own(f, stop)} />
          <Button className={small} disabled={playhead >= stop} onClick={() => own(playhead, stop)}>เริ่มที่ Playhead</Button>
          <span className="text-muted">ถึง</span>
          <TimecodeField value={stop} rate={rate} label="จบส่งออกที่" className="h-9 w-28" onCommit={(f) => f > start && own(start, f)} />
          <Button className={small} disabled={playhead <= start} onClick={() => own(start, playhead)}>จบที่ Playhead</Button>
        </div>
      )}
      {ranges.length === 0 && chosen === WHOLE && (
        <p className="mt-1 text-xs text-muted">ลากบนแถบ Marker เหนือ Timeline เพื่อกำหนดช่วงไว้เลือกที่นี่ได้</p>
      )}
    </fieldset>
  );
}

function PresetBar() {
  const list = useExport((s) => s.presets);
  const key = useExport((s) => s.preset);
  const current = list.find((p) => presetKey(p) === key);
  const own = current?.id != null;
  const group = (label: string, mine: boolean) => {
    const items = list.filter((p) => (p.id !== null) === mine);
    return items.length > 0 && (
      <optgroup label={label}>
        {items.map((p) => <option key={presetKey(p)} value={presetKey(p)}>{p.name}</option>)}
      </optgroup>
    );
  };
  const icon = { size: 16, "aria-hidden": true };
  return (
    <div className="mt-4 text-sm">
      <label>
        Preset
        <select aria-label="Preset" value={key} className={FIELD} onChange={(e) => exporter.usePreset(e.target.value)}>
          {group("มากับโปรแกรม", false)}
          {group("ของฉัน", true)}
        </select>
      </label>
      <div className="mt-1 flex gap-1">
        <KeyButton label="บันทึกค่าเป็น Preset" disabled={false} onClick={exporter.askSave}><Save {...icon} /></KeyButton>
        <KeyButton label="ทำสำเนา Preset" disabled={!current} onClick={() => current && void exporter.duplicate(current)}><CopyPlus {...icon} /></KeyButton>
        <KeyButton label="เปลี่ยนชื่อ Preset" disabled={!own} onClick={() => current && exporter.askRename(current)}><Pencil {...icon} /></KeyButton>
        <KeyButton label="ลบ Preset" disabled={!own} onClick={() => current && exporter.askDelete(current)}><Trash2 {...icon} /></KeyButton>
        <KeyButton label="เก็บ Preset เป็นไฟล์" disabled={!current} onClick={() => current && void exporter.writePreset(current)}><Upload {...icon} /></KeyButton>
        <KeyButton label="นำเข้า Preset จากไฟล์" disabled={false} onClick={() => void exporter.importPreset()}><Download {...icon} /></KeyButton>
      </div>
    </div>
  );
}

/** ตัวเลือกที่ใช้ร่วมกับค่าอื่นไม่ได้ยังอยู่ในรายการ แต่ถูกปิดพร้อมเหตุผล */
function Choices({ field }: { field: ExportField }) {
  const selected = field.choices[field.selected];
  return (
    <label className="mt-4 block min-w-0 text-sm">
      {field.label}
      <select
        aria-label={field.label} title={field.blocked ?? undefined}
        value={optionKey(selected?.value)} disabled={field.blocked !== null} className={FIELD}
        onChange={(e) => exporter.pick(field, e.target.value)}
      >
        {field.choices.map((c) => (
          <option key={optionKey(c.value)} value={optionKey(c.value)} disabled={c.blocked !== null}>
            {c.blocked === null ? c.label : `${c.label} · ${c.blocked}`}
          </option>
        ))}
      </select>
      {field.blocked !== null && <span className="mt-1 block text-xs text-muted">{field.blocked}</span>}
    </label>
  );
}

const MBPS = { min: 0.2, max: 400 };

function Bitrate({ plan }: { plan: ExportPlan }) {
  const value = plan.options.videoKbps / 1000;
  const [text, setText] = useState(String(value));
  useEffect(() => setText(String(value)), [value]);
  const commit = () => {
    const wanted = Number(text);
    if (!text || !Number.isFinite(wanted)) return setText(String(value));
    const mbps = Math.min(MBPS.max, Math.max(MBPS.min, wanted));
    setText(String(mbps));
    if (mbps !== value) exporter.change({ videoKbps: Math.round(mbps * 1000) });
  };
  return (
    <label className="mt-4 block text-sm">
      Bitrate ภาพ (Mbps)
      <input
        type="number" step="any" {...MBPS} value={text} className={FIELD}
        onChange={(e) => setText(e.target.value)} onBlur={commit}
        onKeyDown={(e) => {
          // Enter ยืนยันค่าในช่องนี้ ไม่เริ่มส่งออก
          if (e.key !== "Enter") return;
          e.preventDefault();
          commit();
        }}
      />
    </label>
  );
}

function Running({ project, progress, cancelling, soundOnly }: {
  project: Project;
  progress: ExportProgress | null;
  cancelling: boolean;
  soundOnly: boolean;
}) {
  const phase = progress?.phase ?? "preparing";
  // ไฟล์เสียงมีขั้นเดียว จึงบอกสัดส่วนได้ตั้งแต่ขั้นทำเสียง
  const video = phase === (soundOnly ? "audio" : "video") ? progress : null;
  const length = useLength();
  const { num, den } = project.settings.frameRate;
  // หน่วยเป็นเท่าของเวลาจริง ไฟล์อาจมี frame rate ต่างจากโปรเจกต์
  const duration = (length * den) / num;
  const percent = video ? Math.floor((video.frame / video.total) * 100) : null;
  return (
    <>
      <div className="mt-4 flex justify-between text-sm">
        <span role="status">{cancelling ? "กำลังยกเลิก" : PHASE[phase]}</span>
        {percent !== null && <span className="tabular-nums">{percent}%</span>}
      </div>
      {/* ไม่มี value คือยังบอกสัดส่วนไม่ได้ */}
      <progress aria-label="ความคืบหน้า" max={100} value={percent ?? undefined} className="mt-2 h-2 w-full" />
      <dl className="mt-4 grid min-h-24 grid-cols-2 gap-x-6 gap-y-1 text-sm tabular-nums">
        {video && (
          <>
            {!soundOnly && <Row label="เฟรม">{`${video.frame} จาก ${video.total}`}</Row>}
            <Row label="ขนาดไฟล์">{formatSize(video.bytes)}</Row>
            {video.speed !== null && (
              <Row label="ความเร็ว">
                {soundOnly ? "" : `${video.speed.toFixed(0)} เฟรม/วินาที `}
                {`(${((video.speed * duration) / video.total).toFixed(1)} เท่า)`}
              </Row>
            )}
            {video.secondsLeft !== null && <Row label="เวลา">{formatRemaining(video.secondsLeft)}</Row>}
          </>
        )}
      </dl>
      <div className="mt-6 flex justify-end">
        <Button disabled={cancelling} onClick={exporter.cancel}>ยกเลิกการส่งออก</Button>
      </div>
    </>
  );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <>
      <dt className="text-muted">{label}</dt>
      <dd className="text-right">{children}</dd>
    </>
  );
}

function Done({ result, soundOnly }: { result: ExportFinished; soundOnly: boolean }) {
  return (
    <>
      <p className="mt-3 font-medium break-all">{fileName(result.path)}</p>
      <p className="text-sm break-all text-muted select-text">{result.path}</p>
      <p className="mt-3 text-sm">
        {[formatSize(result.bytes), !soundOnly && `${result.frames} เฟรม`, `ใช้เวลา ${result.seconds.toFixed(1)} วินาที`].filter(Boolean).join(" · ")}
      </p>
      <p className="text-sm text-muted">{soundOnly ? "ตรวจแล้ว เสียงครบตามช่วงที่เลือก" : "ตรวจแล้ว ภาพและเสียงครบตามช่วงที่เลือก"}</p>
      <div className="mt-6 flex justify-end gap-2">
        <Button variant="quiet" onClick={exporter.close}>ปิด</Button>
        <Button onClick={() => exporter.show(false)}>เปิดโฟลเดอร์</Button>
        <Button variant="primary" autoFocus onClick={() => exporter.show(true)}>{soundOnly ? "เปิดไฟล์เสียง" : "เปิดวิดีโอ"}</Button>
      </div>
    </>
  );
}
