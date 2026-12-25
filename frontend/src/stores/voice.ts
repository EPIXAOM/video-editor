import { create } from "zustand";
import type { MicrophoneInfo } from "../generated/MicrophoneInfo";
import type { SessionView } from "../generated/SessionView";
import type { UserError } from "../generated/UserError";
import type { VoiceSettings } from "../generated/VoiceSettings";
import { api } from "../services/api";
import { toUserError } from "../services/errors";
import { actions, useApp } from "./app";
import { player, timelineEnd, usePlayer } from "./player";
import { preferences, usePreferences } from "./preferences";

const POLL_MS = 60;

interface VoiceStore {
  phase: "closed" | "ready" | "countdown" | "recording" | "saving";
  /** null คือยังไม่ได้อ่าน */
  microphones: MicrophoneInfo[] | null;
  /** track ปลายทาง null คือสร้างใหม่พร้อม Filter ที่ตั้งไว้ */
  track: string | null;
  /** ยอดคลื่นล่าสุด 0 ถึง 1 */
  level: number;
  /** วินาทีที่เหลือก่อนเริ่มอัด */
  left: number;
  /** วินาทีที่อัดไปแล้ว */
  seconds: number;
  /** โปรเจกต์ทันทีหลังวางเสียงล่าสุด ใช้ดูว่าเลิกทำแล้วจะทิ้งเสียงนั้นพอดีหรือไม่ */
  taken: SessionView | null;
  notice: string | null;
  error: UserError | null;
  /** ไมค์เปิดอยู่และรับเสียงได้ */
  open: boolean;
}

export const useVoice = create<VoiceStore>(() => ({
  phase: "closed", microphones: null, track: null, level: 0, left: 0, seconds: 0, taken: null, notice: null, error: null, open: false,
}));

const { setState: set, getState: get } = useVoice;

/** การอัดที่กำลังทำ เปลี่ยนเมื่อยกเลิก งานที่ค้างจากครั้งก่อนจึงหยุดเอง */
let run = 0;
let take: { at: number; token: number | null; since: number } | null = null;
let timer: ReturnType<typeof setInterval> | null = null;

const fail = (e: unknown) => set({ error: toUserError(e) });
const wait = (ms: number) => new Promise((done) => setTimeout(done, ms));

async function poll() {
  try {
    const { level, lost } = await api.voiceStatus();
    if (get().phase === "closed") return;
    // ลดลงช้ากว่าขึ้น จะได้อ่านทัน
    set((s) => ({ level: Math.max(level, s.level * 0.85), seconds: take ? (performance.now() - take.since) / 1000 : s.seconds }));
    if (!lost) return;
    stopPolling();
    if (get().phase === "recording") {
      await voice.stop();
      set({ notice: `ไมค์ถูกถอดระหว่างอัด ${get().notice ?? ""}` });
    }
    set({ error: { code: "MICROPHONE_LOST", message: "ไมค์ถูกถอดหรือปิดไป", hint: "เสียบใหม่แล้วเลือกไมค์อีกครั้ง", detail: "" } });
  } catch (e) {
    stopPolling();
    fail(e);
  }
}

function stopPolling() {
  set({ open: false });
  if (timer) clearInterval(timer);
  timer = null;
}

async function openMicrophone() {
  stopPolling();
  set({ error: null, level: 0 });
  try {
    await api.voiceOpen(usePreferences.getState().value?.voice.device ?? null);
    if (get().phase === "closed") return void api.voiceClose();
    timer = setInterval(() => void poll(), POLL_MS);
    set({ open: true });
  } catch (e) {
    fail(e);
  }
}

export const voice = {
  loadMicrophones: async () => {
    try {
      set({ microphones: await api.microphones() });
    } catch (e) {
      fail(e);
    }
  },
  change: (part: Partial<VoiceSettings>) => {
    const old = usePreferences.getState().value?.voice;
    if (!old) return Promise.resolve();
    const saved = preferences.change({ voice: { ...old, ...part } });
    return part.device === undefined || get().phase === "closed" ? saved : saved.then(openMicrophone);
  },
  open: () => {
    if (usePlayer.getState().playing) player.pause();
    set({ phase: "ready", notice: null, error: null, seconds: 0, taken: null });
    void voice.loadMicrophones();
    void openMicrophone();
  },
  retry: () => {
    void voice.loadMicrophones();
    void openMicrophone();
  },
  close: () => {
    run++;
    stopPolling();
    set({ phase: "closed" });
    api.voiceClose().catch(fail);
  },
  choose: (track: string | null) => set({ track }),
  record: async () => {
    const id = ++run;
    if (usePlayer.getState().playing) player.pause();
    set({ phase: "countdown", notice: null, error: null, seconds: 0 });
    for (let left = usePreferences.getState().value?.voice.countdown ?? 0; left > 0; left--) {
      set({ left });
      await wait(1000);
      if (run !== id) return;
    }
    try {
      await api.voiceStart();
      if (run !== id) return void api.voiceCancel();
      const at = usePlayer.getState().frame;
      // ท้าย Timeline ไม่มีอะไรให้เล่น จึงอัดต่อท้ายไปเลย
      usePlayer.setState({ speed: 100 });
      const token = at < timelineEnd() ? player.play() : null;
      take = { at, token, since: performance.now() };
      set({ phase: "recording" });
    } catch (e) {
      set({ phase: "ready" });
      fail(e);
    }
  },
  /** จบแล้ววางลง Timeline Playhead กลับไปจุดเริ่ม จะได้ฟังทันที */
  stop: async () => {
    const now = take;
    if (get().phase !== "recording" || !now) return;
    take = null;
    set({ phase: "saving" });
    player.pause();
    const before = new Set(useApp.getState().view?.project.tracks.flatMap((t) => t.clips.map((c) => c.id)));
    try {
      const { view, seconds, dropped } = await api.voiceStop(now.at, now.token, get().track);
      actions.accept(view);
      const track = view.project.tracks.find((t) => t.clips.some((c) => !before.has(c.id)));
      const clip = track?.clips.find((c) => !before.has(c.id));
      if (clip) useApp.setState({ clips: new Set([clip.id]), selection: new Set(), anchor: null });
      const lost = dropped > 0 ? ` เครื่องเขียนไม่ทัน เสียงขาดไป ${dropped.toFixed(1)} วินาที ควรอัดใหม่` : "";
      set({ taken: view, track: track?.id ?? null, notice: `อัดแล้ว ${seconds.toFixed(1)} วินาที วางใน “${track?.name ?? ""}”${lost}` });
    } catch (e) {
      fail(e);
    }
    player.seek(now.at);
    set({ phase: "ready" });
  },
  /** ยกเลิกระหว่างนับถอยหลัง หรือทิ้งเสียงที่กำลังอัด */
  cancel: () => {
    run++;
    const at = take?.at;
    take = null;
    if (at !== undefined) {
      player.pause();
      player.seek(at);
      set({ notice: "ทิ้งเสียงที่อัดแล้ว Timeline ไม่เปลี่ยน" });
    }
    set({ phase: "ready" });
    api.voiceCancel().catch(fail);
  },
  /** เลิกทำการวางครั้งล่าสุด */
  undoTake: async () => {
    await actions.undo();
    set({ taken: null, notice: "นำเสียงที่เพิ่งอัดออกแล้ว" });
  },
};

export const voiceBusy = () => ["countdown", "recording", "saving"].includes(get().phase);
