import { ChevronLeft, ChevronRight, Folder as FolderIcon, FolderSync, Pin as PinIcon, PinOff } from "lucide-react";
import { useCallback, useLayoutEffect, useMemo, useRef, useState } from "react";
import { ContextMenu, type MenuEntry, type MenuRequest } from "../components/ContextMenu";
import type { BinPin } from "../generated/BinPin";
import type { Folder } from "../generated/Folder";
import { fileName } from "../services/format";
import { actions, useApp } from "../stores/app";
import { library } from "../stores/library";
import { preferences, usePreferences } from "../stores/preferences";
import { useTimeline } from "../stores/timeline";
import { pathTo, treeOf } from "./folders";

/** ระยะขอบของแถบและเศษพิกเซล น้อยกว่านี้ถือว่าเลื่อนสุดแล้ว */
const EDGE = 4;
const NO_PINS: BinPin[] = [];
const NO_FOLDERS: Folder[] = [];

interface Place {
  /** null คือโปรเจกต์ */
  source: string | null;
  /** null คือชั้นนอกสุดของ Smart Bin */
  folder: string | null;
  name: string;
}

const isPinned = ({ source, folder }: Place) =>
  source === null
    ? !!useApp.getState().view?.project.folders?.find((f) => f.id === folder)?.pinned
    : !!usePreferences.getState().value?.binPins.some((p) => p.bin === source && p.folder === folder);

/** โฟลเดอร์ในโปรเจกต์จำไว้กับโปรเจกต์ ส่วนโฟลเดอร์ใน Smart Bin เป็นของเครื่องนี้จึงจำไว้กับโปรแกรม */
function togglePin(place: Place) {
  const { source, folder, name } = place;
  const pinned = !isPinned(place);
  if (source === null) {
    if (folder) void actions.editTimeline({ type: "pinFolder", folder, pinned });
    return;
  }
  const others = (usePreferences.getState().value?.binPins ?? []).filter((p) => p.bin !== source || p.folder !== folder);
  void preferences.change({ binPins: pinned ? [...others, { bin: source, folder, name }] : others });
}

export const pinEntry = (place: Place): MenuEntry =>
  isPinned(place)
    ? { label: "เลิกปักโฟลเดอร์", icon: PinOff, run: () => togglePin(place) }
    : { label: "ปักโฟลเดอร์ไว้บนแถบ", icon: PinIcon, run: () => togglePin(place) };

/** ปุ่มปักของโฟลเดอร์ที่เปิดอยู่ */
export function PinButton(place: Place) {
  // อ่านค่าใหม่เมื่อโปรเจกต์หรือการตั้งค่าเปลี่ยน
  useApp((s) => s.view?.project.folders);
  usePreferences((s) => s.value?.binPins);
  const pinned = isPinned(place);
  const label = pinned ? "เลิกปักโฟลเดอร์นี้" : "ปักโฟลเดอร์นี้ไว้บนแถบ";
  return (
    <button
      type="button" aria-label={label} title={label} aria-pressed={pinned} onClick={() => togglePin(place)}
      className={`grid size-7 shrink-0 place-items-center rounded hover:bg-raised ${pinned ? "text-accent" : "text-muted"}`}
    >
      <PinIcon size={15} aria-hidden fill={pinned ? "currentColor" : "none"} />
    </button>
  );
}

/** ทางลัดไปโฟลเดอร์ที่ปักไว้ ทั้งในโปรเจกต์และใน Smart Bin เลื่อนซ้ายขวาได้ */
export function PinBar() {
  const folders = useApp((s) => s.view?.project.folders ?? NO_FOLDERS);
  const { bins, source, openFolder, openBinFolder } = useApp();
  const binPins = usePreferences((s) => s.value?.binPins ?? NO_PINS);
  const over = useTimeline((s) => s.mediaDrag?.over ?? null);
  const [menu, setMenu] = useState<MenuRequest | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);
  const pins = useMemo(() => {
    const tree = treeOf(folders);
    const own = folders.filter((f) => f.pinned)
      .map((f) => ({ source: null, folder: f.id, name: f.name, title: pathTo(tree, f.id).map((p) => p.name).join(" › ") }));
    // Smart Bin ที่นำออกไปแล้วเปิดไม่ได้ จึงไม่แสดง
    const real = binPins.flatMap((p) => {
      const bin = bins.find((b) => b.id === p.bin);
      return bin ? [{ source: p.bin, folder: p.folder, name: p.name, title: `Smart Bin: ${p.folder ?? bin.path}` }] : [];
    });
    return [...own, ...real];
  }, [folders, binPins, bins]);

  const row = useRef<HTMLDivElement>(null);
  const [room, setRoom] = useState({ left: false, right: false });
  const measure = useCallback(() => {
    const box = row.current;
    if (!box) return;
    const left = box.scrollLeft > EDGE;
    const right = box.scrollLeft + box.clientWidth < box.scrollWidth - EDGE;
    setRoom((old) => (old.left === left && old.right === right ? old : { left, right }));
  }, []);
  const seen = useRef(pins);
  const any = pins.length > 0;
  useLayoutEffect(() => {
    // เพิ่งปักใหม่ ให้เห็นปุ่มนั้นทันที
    const old = new Set(seen.current.map((p) => p.folder ?? p.source));
    const added = pins.findIndex((p) => !old.has(p.folder ?? p.source));
    if (added >= 0) row.current?.children[added]?.scrollIntoView({ block: "nearest", inline: "nearest" });
    seen.current = pins;
    measure();
  }, [pins, measure]);
  useLayoutEffect(() => {
    if (!row.current) return;
    const watch = new ResizeObserver(measure);
    watch.observe(row.current);
    return () => watch.disconnect();
  }, [any, measure]);

  if (!any) return null;
  const arrow = (step: -1 | 1) => {
    const [Icon, label] = step < 0 ? [ChevronLeft, "เลื่อนแถบไปทางซ้าย"] : [ChevronRight, "เลื่อนแถบไปทางขวา"];
    return (
      <button
        type="button" aria-label={label} title={label} disabled={!(step < 0 ? room.left : room.right)}
        className="grid h-7 w-6 shrink-0 place-items-center rounded text-muted hover:bg-raised disabled:opacity-30"
        onClick={() => row.current?.scrollBy({ left: step * row.current.clientWidth * 0.8, behavior: "smooth" })}
      >
        <Icon size={16} aria-hidden />
      </button>
    );
  };
  const overflow = room.left || room.right;
  return (
    <div role="group" aria-label="โฟลเดอร์ที่ปักไว้" className="flex items-center gap-1 px-2 pb-2">
      {overflow && arrow(-1)}
      <div
        ref={row} onScroll={measure} onWheel={(e) => { e.currentTarget.scrollLeft += e.deltaY; }}
        className="flex min-w-0 flex-1 gap-1 overflow-x-auto p-0.5 [scrollbar-width:none]"
      >
        {pins.map((p) => {
          const Icon = p.source === null ? FolderIcon : FolderSync;
          const here = p.source === source && p.folder === (source === null ? openFolder : openBinFolder);
          // วางไฟล์ในโปรเจกต์บนปุ่มเพื่อย้ายเข้าโฟลเดอร์นั้นได้
          const target = p.source === null && source === null && !here;
          return (
            <button
              key={`${p.source}:${p.folder}`} type="button" title={p.title} aria-label={`เปิด ${p.name} ที่ปักไว้`}
              aria-current={here ? "location" : undefined} data-folder={target ? p.folder : undefined}
              onClick={() => library.open(p.source, p.folder, p.name)}
              onContextMenu={(e) => {
                e.preventDefault();
                setMenu({ x: e.clientX, y: e.clientY, items: [pinEntry(p)] });
              }}
              className={`flex h-7 max-w-40 shrink-0 items-center gap-1.5 rounded-full border px-2.5 text-xs hover:bg-raised ${here ? "border-accent bg-raised" : "border-line"} ${target && over === p.folder ? "bg-raised outline-2 outline-accent" : ""}`}
            >
              <Icon size={14} aria-hidden className="shrink-0 text-accent" />
              <span className="truncate">{p.name}</span>
            </button>
          );
        })}
      </div>
      {overflow && arrow(1)}
      {menu && <ContextMenu request={menu} onClose={closeMenu} />}
    </div>
  );
}

/** ที่ปักได้ใน Smart Bin รวมถึงตัว Smart Bin เอง */
export const binPlace = (source: string, path: string, folder: Folder | null): Place => ({
  source, folder: folder?.id ?? null, name: folder?.name ?? (fileName(path) || path),
});
