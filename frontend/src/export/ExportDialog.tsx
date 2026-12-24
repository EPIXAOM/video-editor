import { type ReactNode, useEffect, useState } from "react";
import { Button } from "../components/Button";
import { Modal } from "../components/Modal";
import type { Codec } from "../generated/Codec";
import type { EncoderStatus } from "../generated/EncoderStatus";
import type { ExportFinished } from "../generated/ExportFinished";
import type { ExportPhase } from "../generated/ExportPhase";
import type { ExportProgress } from "../generated/ExportProgress";
import type { Project } from "../generated/Project";
import type { Quality } from "../generated/Quality";
import { api } from "../services/api";
import { fileName, formatSize } from "../services/format";
import { useApp } from "../stores/app";
import { exporter, useExport } from "../stores/export";
import { timelineEnd } from "../stores/player";
import { formatTimecode } from "../timeline/geometry";
import { defaultEncoder, exportSizes, formatRemaining } from "./options";

const FIELD = "mt-1 h-9 w-full rounded-md border border-line bg-base-bg px-3 text-sm";
const BACKEND: Record<EncoderStatus["backend"], string> = {
  nvenc: "การ์ดจอ NVIDIA",
  amf: "การ์ดจอ AMD",
  quickSync: "การ์ดจอ Intel",
  software: "CPU (ช้ากว่า)",
};
const CODECS: { value: Codec; label: string }[] = [
  { value: "H.264", label: "H.264 เปิดได้แทบทุกเครื่อง" },
  { value: "H.265", label: "H.265 ไฟล์เล็กกว่า แต่เครื่องเก่าอาจเปิดไม่ได้" },
];
const QUALITIES: { value: Quality; label: string }[] = [
  { value: "high", label: "สูง" },
  { value: "medium", label: "ปานกลาง" },
  { value: "small", label: "ไฟล์เล็ก" },
];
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
  const title = { settings: "ส่งออกวิดีโอ", running: "กำลังส่งออก", done: "ส่งออกเสร็จแล้ว" }[step.name];
  return (
    <Modal title={title} onClose={exporter.close}>
      <Problem />
      {step.name === "settings" && <SettingsForm project={project} />}
      {step.name === "running" && (
        <Running project={project} progress={step.progress} cancelling={step.cancelling} />
      )}
      {step.name === "done" && <Done result={step.result} />}
    </Modal>
  );
}

function Problem() {
  const error = useExport((s) => s.error);
  const notice = useExport((s) => s.notice);
  if (!error) return notice && <p role="status" className="mt-2 text-sm text-muted">{notice}</p>;
  return (
    <div role="alert" className="mt-4 rounded-md border border-bad bg-bad/10 p-3 text-sm">
      <p className="font-semibold break-words">{error.message}</p>
      <p>{error.hint}</p>
      <details className="mt-1 text-muted">
        <summary>รายละเอียดทางเทคนิค ({error.code})</summary>
        <pre className="mt-1 max-h-32 overflow-auto whitespace-pre-wrap select-text">{error.detail}</pre>
      </details>
    </div>
  );
}

function SettingsForm({ project }: { project: Project }) {
  const encoders = useExport((s) => s.encoders);
  const failed = useExport((s) => s.error !== null);
  const sizes = exportSizes(project.settings);
  const { codec, size, quality, encoder: chosen } = useExport((s) => s.choice);
  const { choose } = exporter;
  const [picking, setPicking] = useState(false);
  const [bytes, setBytes] = useState<number | null>(null);

  const available = encoders?.filter((e) => e.codec === codec) ?? [];
  const encoder = available.some((e) => e.name === chosen) ? chosen : defaultEncoder(available, codec);
  // โปรเจกต์อื่นอาจมีขนาดให้เลือกน้อยกว่า
  const sizeIndex = size < sizes.length ? size : 0;
  const { width, height } = sizes[sizeIndex] ?? project.settings;

  useEffect(() => {
    if (!encoder) return;
    let active = true;
    api.exportEstimate({ width, height, quality, encoder, output: "" }).then(
      (value) => active && setBytes(value),
      () => active && setBytes(null),
    );
    return () => {
      active = false;
    };
  }, [width, height, quality, encoder]);

  return (
    <form
      onSubmit={(e) => {
        e.preventDefault();
        if (!encoder) return;
        setPicking(true);
        void exporter.start({ width, height, quality, encoder }).finally(() => setPicking(false));
      }}
    >
      <Select label="รูปแบบ (ไฟล์ MP4)" value={codec} onChange={(v) => choose({ codec: v as Codec })}>
        {CODECS.map((c) => <option key={c.value} value={c.value}>{c.label}</option>)}
      </Select>
      <div className="grid grid-cols-2 gap-3">
        <Select label="ขนาดภาพ" value={String(sizeIndex)} onChange={(v) => choose({ size: Number(v) })}>
          {sizes.map((s, i) => (
            <option key={s.width} value={i}>{`${s.width}×${s.height}${i === 0 ? " (เท่าโปรเจกต์)" : ""}`}</option>
          ))}
        </Select>
        <Select label="คุณภาพ" value={quality} onChange={(v) => choose({ quality: v as Quality })}>
          {QUALITIES.map((q) => <option key={q.value} value={q.value}>{q.label}</option>)}
        </Select>
      </div>
      <Select label="เข้ารหัสด้วย" value={encoder ?? ""} onChange={(v) => choose({ encoder: v })} disabled={!encoder}>
        {!encoders && <option value="">{failed ? "ตรวจเครื่องไม่สำเร็จ" : "กำลังตรวจเครื่อง"}</option>}
        {encoders && !encoder && <option value="">ไม่มีตัวที่ใช้ได้ในเครื่องนี้</option>}
        {available.map((e) => (
          <option key={e.name} value={e.name} disabled={!e.usable}>
            {`${BACKEND[e.backend]}${e.usable ? "" : " · ใช้ไม่ได้ในเครื่องนี้"}`}
          </option>
        ))}
      </Select>
      <p className="mt-4 text-sm text-muted">
        {`ความยาว ${formatTimecode(timelineEnd(), project.settings.frameRate)}`}
        {bytes !== null && ` · ขนาดไฟล์ประมาณ ${formatSize(bytes)}`}
      </p>
      <div className="mt-6 flex justify-end gap-2">
        <Button variant="quiet" onClick={exporter.close}>ปิด</Button>
        <Button type="submit" variant="primary" disabled={!encoder || picking}>เลือกที่บันทึกแล้วส่งออก</Button>
      </div>
    </form>
  );
}

function Select({ label, value, onChange, disabled, children }: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  disabled?: boolean;
  children: ReactNode;
}) {
  return (
    <label className="mt-4 block text-sm">
      {label}
      <select value={value} disabled={disabled} onChange={(e) => onChange(e.target.value)} className={FIELD}>
        {children}
      </select>
    </label>
  );
}

function Running({ project, progress, cancelling }: {
  project: Project;
  progress: ExportProgress | null;
  cancelling: boolean;
}) {
  const phase = progress?.phase ?? "preparing";
  const video = phase === "video" ? progress : null;
  const { num, den } = project.settings.frameRate;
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
            <Row label="เฟรม">{`${video.frame} จาก ${video.total}`}</Row>
            <Row label="ขนาดไฟล์">{formatSize(video.bytes)}</Row>
            {video.speed !== null && (
              <Row label="ความเร็ว">
                {`${video.speed.toFixed(0)} เฟรม/วินาที (${((video.speed * den) / num).toFixed(1)} เท่า)`}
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

function Done({ result }: { result: ExportFinished }) {
  return (
    <>
      <p className="mt-3 font-medium break-all">{fileName(result.path)}</p>
      <p className="text-sm break-all text-muted select-text">{result.path}</p>
      <p className="mt-3 text-sm">
        {`${formatSize(result.bytes)} · ${result.frames} เฟรม · ใช้เวลา ${result.seconds.toFixed(1)} วินาที`}
      </p>
      <p className="text-sm text-muted">ตรวจแล้ว ภาพและเสียงครบตาม Timeline</p>
      <div className="mt-6 flex justify-end gap-2">
        <Button variant="quiet" onClick={exporter.close}>ปิด</Button>
        <Button onClick={() => exporter.show(false)}>เปิดโฟลเดอร์</Button>
        <Button variant="primary" autoFocus onClick={() => exporter.show(true)}>เปิดวิดีโอ</Button>
      </div>
    </>
  );
}
