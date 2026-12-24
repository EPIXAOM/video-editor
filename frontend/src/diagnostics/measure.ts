import { Channel, invoke } from "@tauri-apps/api/core";
import type { DiagnosticsInfo } from "../generated/DiagnosticsInfo";
import type { StreamReport } from "../generated/StreamReport";
import { type Frame, parseFrame, readPatternIndex } from "../preview/frame";
import type { YuvRenderer } from "../preview/YuvRenderer";
import { type Summary, summarize } from "./stats";

const SEEKS = 30;
const DRAIN_TIMEOUT_MS = 5000;

export interface StreamResult {
  sent: number;
  received: number;
  drawn: number;
  dropped: number;
  droppedPercent: number;
  wrongFrame: number;
  decoderLate: number;
  /** จาก Rust ส่ง จนหน้าเว็บสั่งวาด */
  latencyMs: Summary;
  /** ช่วงห่างระหว่างเฟรมที่วาด ค่าที่ควรเป็นคือ 33.3 */
  drawIntervalMs: Summary;
  passed: boolean;
}

export interface SeekResult {
  count: number;
  wrongFrame: number;
  timeMs: Summary;
  passed: boolean;
}

/** อ่านหมายเลขเฟรมจากพิกเซลที่ GPU วาดจริง ไม่ใช่จากข้อมูลที่รับมา */
function readDrawnIndex(renderer: YuvRenderer): number {
  const block = Math.floor(renderer.width / 60);
  const half = Math.floor(block / 2);
  let index = 0;
  for (let bit = 0; bit < 16; bit++) {
    const [, green] = renderer.readPixel(bit * block + half, half);
    if (green > 128) index |= 1 << bit;
  }
  return index;
}

const nextPaint = () => new Promise<number>((resolve) => requestAnimationFrame(resolve));
const now = () => performance.timeOrigin + performance.now();

export async function measureStream(
  info: DiagnosticsInfo,
  renderer: YuvRenderer,
  onProgress: (fraction: number) => void,
): Promise<StreamResult> {
  const total = info.streamSeconds * info.fps;
  const latency: number[] = [];
  const intervals: number[] = [];
  let pending: Frame | null = null;
  let received = 0;
  let drawn = 0;
  let wrongFrame = 0;
  let lastDraw = 0;
  let running = true;

  const channel = new Channel<ArrayBuffer>();
  channel.onmessage = (buffer) => {
    received++;
    // เฟรมเก่าที่ยังไม่ได้วาดถูกแทนที่ เท่ากับเฟรมตก
    pending = parseFrame(buffer, info.headerLen);
  };

  const paint = () => {
    if (pending) {
      const frame: Frame = pending;
      pending = null;
      renderer.draw(frame.yuv);
      const time = now();
      latency.push(time - frame.sentAt);
      if (lastDraw > 0) intervals.push(time - lastDraw);
      lastDraw = time;
      drawn++;
      if (readPatternIndex(frame.yuv, info.width) !== frame.index % info.videoFrames) wrongFrame++;
      if (drawn % info.fps === 0) onProgress((frame.index + 1) / total);
    }
    if (running) requestAnimationFrame(paint);
  };
  requestAnimationFrame(paint);

  try {
    const report = await invoke<StreamReport>("run_stream", {
      seconds: info.streamSeconds,
      frames: channel,
    });
    // คำสั่งอาจตอบกลับก่อนเฟรมท้าย ๆ มาถึง
    const deadline = now() + DRAIN_TIMEOUT_MS;
    while ((received < report.sent || pending) && now() < deadline) await nextPaint();

    const dropped = report.sent - drawn;
    const droppedPercent = (dropped / report.sent) * 100;
    return {
      sent: report.sent,
      received,
      drawn,
      dropped,
      droppedPercent,
      wrongFrame,
      decoderLate: report.decoderLate,
      latencyMs: summarize(latency),
      drawIntervalMs: summarize(intervals),
      passed: droppedPercent <= 1 && wrongFrame === 0,
    };
  } finally {
    running = false;
  }
}

export async function measureSeek(
  info: DiagnosticsInfo,
  renderer: YuvRenderer,
  onProgress: (fraction: number) => void,
): Promise<SeekResult> {
  const times: number[] = [];
  let wrongFrame = 0;
  for (let i = 0; i < SEEKS; i++) {
    // กระจายทั่ววิดีโอแบบไม่เรียงลำดับ และได้ชุดเดิมทุกครั้งเพื่อเทียบผลได้
    const index = (i * 1103 + 211) % info.videoFrames;
    const started = performance.now();
    const buffer = await invoke<ArrayBuffer>("seek_frame", { index });
    const frame = parseFrame(buffer, info.headerLen);
    await nextPaint();
    renderer.draw(frame.yuv);
    times.push(performance.now() - started);
    if (readDrawnIndex(renderer) !== index) wrongFrame++;
    onProgress((i + 1) / SEEKS);
  }
  const timeMs = summarize(times);
  return { count: SEEKS, wrongFrame, timeMs, passed: timeMs.median <= 250 && wrongFrame === 0 };
}
