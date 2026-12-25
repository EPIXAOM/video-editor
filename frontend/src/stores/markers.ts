import { create } from "zustand";
import type { Marker } from "../generated/Marker";
import type { MarkerColor } from "../generated/MarkerColor";
import type { MarkerPatch } from "../generated/MarkerPatch";
import { actions, useApp } from "./app";
import { player, usePlayer } from "./player";

export const MARKER_COLORS: Record<MarkerColor, { label: string; css: string }> = {
  blue: { label: "น้ำเงิน", css: "#5aa9ff" },
  green: { label: "เขียว", css: "#5bd18b" },
  yellow: { label: "เหลือง", css: "#ffd84d" },
  orange: { label: "ส้ม", css: "#ff9f45" },
  red: { label: "แดง", css: "#ff7a70" },
  purple: { label: "ม่วง", css: "#c792ff" },
};

/** Marker ที่กำลังเปิดหน้าต่างแก้ไข */
export const useMarkers = create<{ editing: string | null }>(() => ({ editing: null }));

const NONE: Marker[] = [];
export const markersOf = (): Marker[] => useApp.getState().view?.project.markers ?? NONE;

export const markers = {
  add: (marker: MarkerPatch) => actions.editTimeline({ type: "addMarker", marker }),
  set: (id: string, marker: MarkerPatch) => actions.editTimeline({ type: "setMarker", id, marker }),
  remove: (...ids: string[]) => actions.editTimeline({ type: "removeMarkers", ids }),
  edit: (editing: string | null) => useMarkers.setState({ editing }),
  /** กดซ้ำที่เดิมคือเปิดแก้ Marker ที่มีอยู่ ไม่ซ้อนกันสองอัน */
  addAtPlayhead: () => {
    const start = usePlayer.getState().frame;
    const same = markersOf().find((m) => m.start === start && m.length === 0);
    if (same) markers.edit(same.id);
    else void markers.add({ start });
  },
  jump: (direction: 1 | -1) => {
    const now = usePlayer.getState().frame;
    const stops = [...new Set(markersOf().flatMap((m) => [m.start, m.start + m.length]))].sort((a, b) => a - b);
    const next = direction === 1 ? stops.find((f) => f > now) : stops.filter((f) => f < now).at(-1);
    if (next !== undefined) player.seek(next);
  },
};
