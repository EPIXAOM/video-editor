import { invoke } from "@tauri-apps/api/core";
import { type ReactNode, useCallback, useEffect, useRef, useState } from "react";
import type { DiagnosticsInfo } from "../generated/DiagnosticsInfo";
import type { EncoderStatus } from "../generated/EncoderStatus";
import type { GraphicsAdapter } from "../generated/GraphicsAdapter";
import type { UserError } from "../generated/UserError";
import { toUserError } from "../services/errors";
import { YuvRenderer } from "../preview/YuvRenderer";
import { measureSeek, measureStream, type SeekResult, type StreamResult } from "./measure";

interface Results {
  stream?: StreamResult;
  seek?: SeekResult;
  encoders?: EncoderStatus[];
  graphics?: GraphicsAdapter;
}
type Task = Exclude<keyof Results, "graphics">;

const TASK_LABEL: Record<Task, string> = {
  stream: "ทดสอบความลื่นของ Preview",
  seek: "ทดสอบความเร็ว seek",
  encoders: "ตรวจ encoder และการ์ดจอ",
};
const BACKEND_LABEL: Record<EncoderStatus["backend"], string> = {
  nvenc: "NVIDIA NVENC",
  amf: "AMD AMF",
  quickSync: "Intel Quick Sync",
  software: "ซอฟต์แวร์",
};

const ms = (value: number) => `${value.toFixed(1)} ms`;

export function DiagnosticsPage({ onBack }: { onBack: () => void }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const renderer = useRef<YuvRenderer | null>(null);
  const autoStarted = useRef(false);
  const [info, setInfo] = useState<DiagnosticsInfo | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [progress, setProgress] = useState<number | null>(null);
  const [results, setResults] = useState<Results>({});
  const [error, setError] = useState<UserError | null>(null);

  useEffect(() => {
    invoke<DiagnosticsInfo>("diagnostics_info").then(setInfo, (e) => setError(toUserError(e)));
  }, []);

  const run = useCallback(async (task: Task, info: DiagnosticsInfo): Promise<Results> => {
    if (task === "encoders") {
      setBusy(TASK_LABEL.encoders);
      const [encoders, graphics] = await Promise.all([
        invoke<EncoderStatus[]>("check_encoders"),
        invoke<GraphicsAdapter>("graphics_adapter"),
      ]);
      return { encoders, graphics };
    }
    setBusy("กำลังเตรียมวิดีโอทดสอบ ครั้งแรกใช้เวลาสักครู่");
    await invoke("prepare_test_video");
    setBusy(TASK_LABEL[task]);
    if (!canvas.current) throw new Error("no canvas");
    renderer.current ??= new YuvRenderer(canvas.current, info.width, info.height);
    return task === "stream"
      ? { stream: await measureStream(info, renderer.current, setProgress) }
      : { seek: await measureSeek(info, renderer.current, setProgress) };
  }, []);

  const start = useCallback(
    async (tasks: Task[], info: DiagnosticsInfo) => {
      setError(null);
      const all: Results = {};
      let failure: UserError | null = null;
      try {
        for (const task of tasks) {
          setProgress(null);
          Object.assign(all, await run(task, info));
          setResults((old) => ({ ...old, ...all }));
        }
      } catch (e) {
        failure = toUserError(e);
        setError(failure);
      } finally {
        setBusy(null);
        setProgress(null);
      }
      return { ...all, error: failure };
    },
    [run],
  );

  useEffect(() => {
    if (!info?.autoRun || autoStarted.current) return;
    autoStarted.current = true;
    void start(["stream", "seek", "encoders"], info).then(async (all) => {
      await invoke("finish_bench", {
        report: { ...all, info, userAgent: navigator.userAgent },
      });
    });
  }, [info, start]);

  const { stream, seek, encoders, graphics } = results;
  return (
    <main className="mx-auto flex h-screen max-w-6xl flex-col gap-5 overflow-auto p-6">
      <header>
        <button type="button" disabled={busy !== null} onClick={onBack} className="mb-3 text-sm text-muted underline hover:text-ink disabled:opacity-50">
          กลับ
        </button>
        <h1 className="text-xl font-semibold">ตรวจความพร้อมของเครื่อง</h1>
        <p className="mt-1 max-w-[70ch] text-sm text-muted">
          วัดว่าเครื่องนี้แสดงวิดีโอได้ลื่นและส่งออกด้วยอะไรได้บ้าง ส่วนตัดต่อจะมาใน Milestone ถัดไป
        </p>
      </header>

      <div className="flex flex-wrap gap-2">
        {(Object.keys(TASK_LABEL) as Task[]).map((task) => (
          <button
            key={task}
            type="button"
            disabled={busy !== null || info === null}
            onClick={() => info && void start([task], info)}
            className="rounded-md border border-line bg-panel px-4 py-2 text-sm hover:border-muted disabled:opacity-50"
          >
            {TASK_LABEL[task]}
          </button>
        ))}
      </div>

      <p role="status" className="min-h-5 text-sm text-accent">
        {busy && `${busy}${progress === null ? "" : ` ${Math.round(progress * 100)}%`}`}
      </p>

      {error && (
        <div role="alert" className="rounded-md border border-bad p-4 text-sm">
          <p className="font-semibold">{error.message}</p>
          <p className="mt-1">{error.hint}</p>
          <details className="mt-2 text-muted">
            <summary>รายละเอียดทางเทคนิค ({error.code})</summary>
            <pre className="mt-1 whitespace-pre-wrap">{error.detail}</pre>
          </details>
        </div>
      )}

      <div className="grid gap-5 lg:grid-cols-[3fr_2fr]">
        <canvas ref={canvas} className="aspect-video w-full rounded-md bg-black" />
        <div className="flex flex-col gap-5">
          {stream && (
            <Section title="ความลื่นของ Preview" passed={stream.passed}>
              <Row label="เฟรมที่แสดง" value={`${stream.drawn} จาก ${stream.sent}`} />
              <Row label="เฟรมตก" value={`${stream.dropped} (${stream.droppedPercent.toFixed(2)}%)`} />
              <Row label="ภาพผิดเฟรม" value={`${stream.wrongFrame}`} />
              <Row label="ถอดรหัสช้า" value={`${stream.decoderLate}`} />
              <Row label="เวลาส่ง (กลาง / p95)" value={`${ms(stream.latencyMs.median)} / ${ms(stream.latencyMs.p95)}`} />
            </Section>
          )}
          {seek && (
            <Section title="ความเร็ว seek" passed={seek.passed}>
              <Row label="ค่ากลาง" value={ms(seek.timeMs.median)} />
              <Row label="p95" value={ms(seek.timeMs.p95)} />
              <Row label="ภาพผิดเฟรม" value={`${seek.wrongFrame} จาก ${seek.count}`} />
            </Section>
          )}
        </div>
      </div>

      {graphics && (
        <p data-testid="graphics-adapter">
          <span className="text-muted">การ์ดจอที่ใช้ซ้อนภาพ: </span>
          {graphics.problem ? (
            <span className="text-bad">ใช้ไม่ได้ ({graphics.problem})</span>
          ) : graphics.software ? (
            <span className="text-bad">ไม่มีการ์ดจอที่ใช้ได้ ใช้ WARP ของ Windows แทน ภาพที่ย่อหรือหมุนจะแสดงช้า</span>
          ) : (
            `${graphics.name} (${graphics.backend})`
          )}
        </p>
      )}
      {encoders && (
        <table className="w-full text-left text-sm">
          <thead className="text-muted">
            <tr>
              <th className="py-2 pr-4 font-normal">ชนิด</th>
              <th className="py-2 pr-4 font-normal">Codec</th>
              <th className="py-2 pr-4 font-normal">ผล</th>
            </tr>
          </thead>
          <tbody>
            {encoders.map((e) => (
              <tr key={e.name} className="border-t border-line align-top">
                <td className="py-2 pr-4">{BACKEND_LABEL[e.backend]}</td>
                <td className="py-2 pr-4">{e.codec}</td>
                <td className="py-2 pr-4">
                  {e.usable ? (
                    <span className="text-good">ใช้ได้</span>
                  ) : (
                    <details>
                      <summary className="text-bad">ใช้ไม่ได้บนเครื่องนี้</summary>
                      <pre className="whitespace-pre-wrap text-muted">{e.detail}</pre>
                    </details>
                  )}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </main>
  );
}

function Section(props: { title: string; passed: boolean; children: ReactNode }) {
  return (
    <section>
      <h2 className="flex justify-between text-sm font-semibold">
        {props.title}
        <span className={props.passed ? "text-good" : "text-bad"}>
          {props.passed ? "ผ่านเกณฑ์" : "ไม่ผ่านเกณฑ์"}
        </span>
      </h2>
      <dl className="mt-2 text-sm">{props.children}</dl>
    </section>
  );
}

function Row({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex justify-between border-t border-line py-1.5">
      <dt className="text-muted">{label}</dt>
      <dd className="tabular-nums">{value}</dd>
    </div>
  );
}
