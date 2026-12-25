import { create } from "zustand";
import type { Clip } from "../generated/Clip";
import type { Project } from "../generated/Project";
import type { Track } from "../generated/Track";
import { api } from "../services/api";
import { clipEnd } from "../timeline/geometry";
import { actions, attempt, useApp } from "./app";
import { player, usePlayer } from "./player";

const SECONDS = 3;

/** track คำบรรยายที่กำลังแก้ null คือ track แรกที่พบ */
export const useSubtitles = create<{ track: string | null }>(() => ({ track: null }));

export const subtitleTracks = (project: Project): Track[] => project.tracks.filter((t) => t.subtitles);

export function chosenTrack(project: Project, chosen: string | null): Track | undefined {
  const all = subtitleTracks(project);
  return all.find((t) => t.id === chosen) ?? all[0];
}

const current = () => {
  const project = useApp.getState().view?.project;
  return project && { project, track: chosenTrack(project, useSubtitles.getState().track) };
};

const select = (id: string) => useApp.setState({ clips: new Set([id]), selection: new Set(), anchor: null });

/** ให้พิมพ์ในบรรทัดนั้นได้ทันที รายการเลื่อนไปหาบรรทัดที่เลือกเอง */
function focus(id: string) {
  select(id);
  setTimeout(() => {
    const field = document.querySelector<HTMLTextAreaElement>(`[data-cue="${id}"] textarea`);
    field?.focus();
    field?.select();
  }, 60);
}

export const subtitles = {
  choose: (track: string) => useSubtitles.setState({ track }),
  /** รูปแบบและตำแหน่งตามบรรทัดก่อนหน้า ทั้งเรื่องจึงเหมือนกันโดยไม่ต้องตั้งซ้ำ */
  addAtPlayhead: async () => {
    const now = current();
    if (!now) return;
    if (useApp.getState().workspace === "edit") useApp.setState({ library: "subtitles" });
    const { project, track } = now;
    const at = usePlayer.getState().frame;
    const under = track?.clips.find((c) => c.start <= at && at < clipEnd(c));
    if (under) {
      focus(under.id);
      useApp.setState({ notice: "ตรงนี้มีคำบรรยายอยู่แล้ว แก้ได้เลย หรือเลื่อน Playhead ไปที่ว่าง" });
      return;
    }
    const like: Clip | undefined = track?.clips.filter((c) => c.text && c.start < at).at(-1) ?? track?.clips.find((c) => c.text);
    await attempt(async () => {
      const style = like?.text
        ? { text: like.text, x: like.transform?.x.value ?? 0, y: like.transform?.y.value ?? 0 }
        : await api.subtitleStyle();
      const { num, den } = project.settings.frameRate;
      const cue = { start: at, duration: Math.round((SECONDS * num) / den), content: "คำบรรยาย" };
      await actions.editTimeline({ type: "addSubtitles", ...(track ? { track: track.id } : {}), ...style, cues: [cue] });
    });
    const added = current()?.track?.clips.find((c) => c.start === at);
    if (added) focus(added.id);
  },
  import: () =>
    attempt(async () => {
      const before = new Set(useApp.getState().view?.project.tracks.map((t) => t.id));
      const result = await api.importSubtitles();
      if (!result) return;
      actions.accept(result.view);
      const added = result.view.project.tracks.find((t) => !before.has(t.id));
      if (added) subtitles.choose(added.id);
      useApp.setState({ library: "subtitles", notice: `นำเข้าคำบรรยาย ${result.count} บรรทัด ไว้ใน “${added?.name ?? ""}”` });
    }),
  export: (track: string) =>
    attempt(async () => {
      const path = await api.exportSubtitles(track);
      if (path) useApp.setState({ notice: `ส่งออกคำบรรยายแล้วที่ ${path}` });
    }),
  shareStyle: async (clip: string) => {
    const before = useApp.getState().view;
    await actions.editTimeline({ type: "shareTextStyle", clip });
    if (useApp.getState().view !== before && !useApp.getState().error) useApp.setState({ notice: "ทุกบรรทัดใช้รูปแบบเดียวกับบรรทัดนี้แล้ว" });
  },
  open: (clip: Clip) => {
    select(clip.id);
    player.seek(clip.start);
  },
};
