import { create } from "zustand";
import { clearPeaks, receiveLevels } from "../audio/meters";
import type { PlayerMessage } from "../generated/PlayerMessage";
import { type Picture, parsePicture } from "../preview/frame";
import { api } from "../services/api";
import { toUserError } from "../services/errors";
import { useApp } from "./app";

const DELAY_KEY = "audioDelayMs";

interface PlayerStore {
  /** ตำแหน่ง Playhead เป็นเฟรม */
  frame: number;
  playing: boolean;
  /** ชดเชยลำโพงที่เสียงออกช้า เป็นค่าของเครื่อง ไม่ใช่ของโปรเจกต์ */
  audioDelayMs: number;
  /** ความเร็วการเล่นเป็นร้อยละ ไม่ใช่ 100 จะไม่มีเสียง */
  speed: number;
}

export const PLAY_SPEEDS = [25, 50, 100, 200, 400];

export const usePlayer = create<PlayerStore>(() => ({
  frame: 0,
  playing: false,
  audioDelayMs: Number(localStorage.getItem(DELAY_KEY)) || 0,
  speed: 100,
}));

const { setState: set, getState: get } = usePlayer;

/** เพิ่มทุกครั้งที่สั่ง เพื่อไม่ให้ข้อมูลที่ค้างจากคำสั่งก่อนดึง Playhead กลับ */
let token = 0;
let latest: Picture | null = null;
let draw: ((picture: Picture) => void) | null = null;

/** ภาพไม่ผ่าน React เพราะมา 30 ครั้งต่อวินาที */
export function showPicturesWith(renderer: (picture: Picture) => void): () => void {
  draw = renderer;
  if (latest) renderer(latest);
  return () => {
    draw = null;
  };
}

function receive(message: ArrayBuffer | PlayerMessage) {
  if (message instanceof ArrayBuffer) {
    latest = parsePicture(message);
    draw?.(latest);
    if (get().playing && latest.token === token) set({ frame: latest.frame });
  } else if (message.type === "problem") {
    useApp.setState({ error: message.error });
  } else if (message.type === "levels") {
    if (get().playing) receiveLevels(message.ids, message.tracks, message.master);
  } else if (message.token === token) {
    set({ playing: message.playing, frame: message.frame });
  }
}

export const attachPlayer = () => api.playerAttach(receive);

const report = (e: unknown) => useApp.setState({ error: toUserError(e) });

export function timelineEnd(): number {
  const tracks = useApp.getState().view?.project.tracks ?? [];
  return Math.max(0, ...tracks.map((t) => {
    const last = t.clips.at(-1);
    return last ? last.start + last.duration : 0;
  }));
}

export const player = {
  /** คืน token ของการเล่นครั้งนี้ null ถ้าไม่มีอะไรให้เล่น */
  play: (): number | null => {
    const end = timelineEnd();
    if (end === 0) return null;
    const from = get().frame >= end ? 0 : get().frame;
    set({ frame: from, playing: true });
    clearPeaks();
    api.playerPlay(from, ++token, get().audioDelayMs, get().speed).catch(report);
    return token;
  },
  pause: () => {
    api.playerPause().catch(report);
  },
  toggle: () => {
    if (get().playing) player.pause();
    else player.play();
  },
  /** ถ้ากำลังเล่น เล่นต่อจากตำแหน่งเดิมด้วยความเร็วใหม่ */
  setSpeed: (speed: number) => {
    set({ speed });
    if (get().playing) player.play();
  },
  /** ขณะเล่น ขยับไปค่าถัดไปใน `PLAY_SPEEDS` ขณะหยุด เร็วขึ้นคือเริ่มที่ปกติ ช้าลงคือเริ่มที่ 50% */
  shuttle: (direction: 1 | -1) => {
    if (!get().playing) {
      set({ speed: direction === 1 ? 100 : 50 });
      player.play();
      return;
    }
    const index = PLAY_SPEEDS.indexOf(get().speed);
    const next = PLAY_SPEEDS[Math.max(0, Math.min(PLAY_SPEEDS.length - 1, index + direction))];
    if (next !== undefined && next !== get().speed) player.setSpeed(next);
  },
  seek: (frame: number) => {
    const target = Math.max(0, Math.min(Math.round(frame), timelineEnd()));
    if (target === get().frame && !get().playing) return;
    set({ frame: target });
    api.playerSeek(target, ++token).catch(report);
  },
  /** เดินทีละเฟรมจะหยุดเล่นก่อนเสมอ */
  step: (frames: number) => {
    if (get().playing) player.pause();
    player.seek(get().frame + frames);
  },
  setAudioDelay: (ms: number) => {
    const audioDelayMs = Math.max(0, Math.min(500, Math.round(ms) || 0));
    localStorage.setItem(DELAY_KEY, String(audioDelayMs));
    set({ audioDelayMs });
  },
};
