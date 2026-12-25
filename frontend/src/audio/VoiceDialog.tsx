import { CircleStop, Mic, Pause, Play, Settings, Undo2 } from "lucide-react";
import { type KeyboardEvent, useEffect, useRef } from "react";
import { Button } from "../components/Button";
import { useApp } from "../stores/app";
import { player, usePlayer } from "../stores/player";
import { openFold } from "../components/Fold";
import { usePreferences } from "../stores/preferences";
import { useVoice, voice } from "../stores/voice";
import { formatTimecode } from "../timeline/geometry";
import { useAudio, audio } from "./store";
import { CountdownSelect, DeviceSelect } from "./VoiceSettingsForm";

const FIELD = "h-9 w-full rounded-md border border-line bg-base-bg px-2 text-sm";

export function VoiceDialog() {
  const open = useVoice((s) => s.phase !== "closed");
  const project = useApp((s) => s.view !== null);
  return open && project ? <Recorder /> : null;
}

/** อยู่ด้านล่างจอโดยไม่บังภาพ เพราะต้องดูภาพไปพูดไป */
function Recorder() {
  const phase = useVoice((s) => s.phase);
  const error = useVoice((s) => s.error);
  const notice = useVoice((s) => s.notice);
  const dialog = useRef<HTMLDialogElement>(null);
  const main = useRef<HTMLButtonElement>(null);
  useEffect(() => dialog.current?.showModal(), []);
  // ปุ่มเปลี่ยนตามขั้นตอน โฟกัสต้องอยู่ที่ปุ่มหลัก Space และ Esc จึงใช้ได้เสมอ
  const open = useVoice((s) => s.open);
  useEffect(() => main.current?.focus(), [phase, open]);

  const keys = (e: KeyboardEvent) => {
    if (e.key !== "Escape" && e.code !== "Space") return;
    if (phase === "ready" && e.key !== "Escape") return;
    e.preventDefault();
    if (e.repeat) return;
    if (phase === "ready") voice.close();
    else if (phase === "countdown") voice.cancel();
    else if (phase === "recording") void voice.stop();
  };
  return (
    <dialog
      ref={dialog} aria-label="อัดเสียงพากย์" onKeyDown={keys} onCancel={(e) => e.preventDefault()}
      className="mx-auto mt-auto mb-3 w-[min(46rem,96vw)] rounded-lg border border-line bg-panel p-4 text-sm text-ink shadow-2xl backdrop:bg-transparent"
    >
      <div className="flex items-center gap-3">
        <h2 className="shrink-0 font-semibold">อัดเสียงพากย์</h2>
        <Meter />
      </div>
      {error && (
        <div role="alert" className="mt-3 flex items-start gap-3 rounded-md border border-bad bg-bad/10 p-3">
          <p className="min-w-0 flex-1"><span className="font-semibold">{error.message}</span><br />{error.hint}</p>
          {phase === "ready" && !open && <Button onClick={voice.retry}>ลองใหม่</Button>}
        </div>
      )}
      {phase === "ready" ? <Ready main={main} /> : <Busy main={main} />}
      {phase === "ready" && notice && <p role="status" className="mt-2 text-muted">{notice}</p>}
    </dialog>
  );
}

function Ready({ main }: { main: React.RefObject<HTMLButtonElement | null> }) {
  const project = useApp((s) => s.view?.project);
  const view = useApp((s) => s.view);
  const taken = useVoice((s) => s.taken);
  const open = useVoice((s) => s.open);
  const chosen = useVoice((s) => s.track);
  const settings = usePreferences((s) => s.value?.voice);
  const catalog = useAudio((s) => s.catalog);
  const playing = usePlayer((s) => s.playing);
  const frame = usePlayer((s) => s.frame);
  useEffect(() => {
    if (!useAudio.getState().catalog) void audio.load();
  }, []);
  if (!project || !settings) return null;
  const tracks = project.tracks.filter((t) => t.kind === "audio");
  const track = tracks.find((t) => t.id === chosen);
  const filters = (track ? track.filters : settings.filters).filter((f) => f.enabled);
  const names = filters.map((f) => catalog?.filters.find((s) => s.kind === f.kind)?.label ?? "").join(" → ");
  return (
    <>
      <div className="mt-3 grid grid-cols-[1fr_1fr_auto] gap-3">
        <label className="min-w-0">ไมค์<DeviceSelect className={FIELD} /></label>
        <label className="min-w-0">
          วางใน
          <select aria-label="วางใน" value={track?.id ?? ""} className={FIELD} onChange={(e) => voice.choose(e.target.value || null)}>
            <option value="">แทร็กใหม่ พร้อม Filter ที่ตั้งไว้</option>
            {tracks.map((t) => <option key={t.id} value={t.id} disabled={t.locked}>{t.locked ? `${t.name} (ล็อกอยู่)` : t.name}</option>)}
          </select>
        </label>
        <label>นับถอยหลัง<CountdownSelect className={FIELD} /></label>
      </div>
      <div className="mt-2 flex items-center gap-2">
        <p className="min-w-0 flex-1 truncate text-muted" title={names}>{names ? `Filter: ${names}` : "ไม่มี Filter ตั้งไว้"}</p>
        <button type="button" className="flex h-7 shrink-0 items-center gap-1 rounded-md bg-raised px-2 text-xs hover:text-accent" onClick={() => {
          openFold("voice-filters");
          useApp.setState({ dialog: "preferences", preferencesTab: "voice" });
        }}>
          <Settings size={14} aria-hidden />ตั้ง Filter ล่วงหน้า
        </button>
      </div>
      <div className="mt-3 flex items-center gap-2">
        <span className="mr-auto text-muted tabular-nums">{`เริ่มที่ ${formatTimecode(frame, project.settings.frameRate)}`}</span>
        {taken !== null && taken === view && (
          <Button variant="quiet" onClick={() => void voice.undoTake()}><Undo2 size={16} aria-hidden />ทิ้งที่เพิ่งอัด</Button>
        )}
        <Button variant="quiet" disabled={project.tracks.every((t) => t.clips.length === 0)} onClick={player.toggle}>
          {playing ? <Pause size={16} aria-hidden /> : <Play size={16} aria-hidden />}{playing ? "หยุด" : "ฟัง"}
        </Button>
        <Button variant="quiet" onClick={voice.close}>ปิด</Button>
        <Button ref={main} variant="primary" disabled={!open} onClick={() => void voice.record()}><Mic size={16} aria-hidden />เริ่มอัด</Button>
      </div>
    </>
  );
}

function Busy({ main }: { main: React.RefObject<HTMLButtonElement | null> }) {
  const phase = useVoice((s) => s.phase);
  const left = useVoice((s) => s.left);
  const seconds = useVoice((s) => s.seconds);
  const minutes = Math.floor(seconds / 60);
  return (
    <div className="mt-3 flex items-center gap-4">
      {phase === "countdown" && <p role="status" className="flex-1 text-2xl font-semibold tabular-nums">{left > 0 ? left : "เริ่ม"}</p>}
      {phase === "recording" && (
        <p role="status" className="flex flex-1 items-center gap-3 text-2xl font-semibold tabular-nums">
          <span aria-hidden className="size-3 rounded-full bg-bad" />
          <span className="sr-only">กำลังอัด</span>{`${minutes}:${(seconds % 60).toFixed(1).padStart(4, "0")}`}
        </p>
      )}
      {phase === "saving" && <p role="status" className="flex-1">กำลังวางลง Timeline</p>}
      {phase === "recording" && <Button variant="quiet" onClick={voice.cancel}>ทิ้ง</Button>}
      {phase === "countdown" && <Button ref={main} onClick={voice.cancel}>ยกเลิก (Esc)</Button>}
      {phase === "recording" && <Button ref={main} variant="primary" onClick={() => void voice.stop()}><CircleStop size={16} aria-hidden />หยุดและวาง (Space)</Button>}
    </div>
  );
}

const FLOOR = -60;

/** ระดับเสียงที่ไมค์รับ ควรอยู่ช่วงเขียว แดงคือเสียงแตกแล้ว */
function Meter() {
  const level = useVoice((s) => s.level);
  const db = level > 0 ? 20 * Math.log10(level) : FLOOR;
  const width = Math.max(0, Math.min(1, (db - FLOOR) / -FLOOR)) * 100;
  const loud = db > -1;
  return (
    <div className="flex min-w-0 flex-1 items-center gap-2 text-xs text-muted">
      <div
        role="meter" aria-label="ระดับเสียงไมค์" aria-valuemin={FLOOR} aria-valuemax={0} aria-valuenow={Math.round(Math.max(FLOOR, Math.min(0, db)))}
        className="h-2 min-w-0 flex-1 overflow-hidden rounded-full bg-raised"
      >
        <div className={`h-full ${loud ? "bg-bad" : db > -9 ? "bg-accent" : "bg-good"}`} style={{ width: `${width}%` }} />
      </div>
      <span className="w-24 shrink-0 tabular-nums">{loud ? "ดังเกินไป" : level > 0 ? `${db.toFixed(0)} dB` : "ยังไม่มีเสียง"}</span>
    </div>
  );
}
