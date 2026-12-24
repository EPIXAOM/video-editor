import { CircleCheck, FileWarning, Image, LayoutGrid, List, type LucideIcon, ListFilter, Music, Search, Video } from "lucide-react";
import { type MouseEvent, type PointerEvent, useCallback, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Button, CommandButton } from "../components/Button";
import { ContextMenu, type MenuRequest } from "../components/ContextMenu";
import type { MediaKind } from "../generated/MediaKind";
import type { MediaRef } from "../generated/MediaRef";
import { fileName, formatDuration, formatFrameRate } from "../services/format";
import { useThumbnail } from "../services/thumbnails";
import { actions, browserMedia, useApp } from "../stores/app";
import { preferences, usePreferences } from "../stores/preferences";
import { frameAtX, isOverTimeline, trackAt, useTimeline } from "../stores/timeline";
import { nextSelection, type SortKey, visibleMedia } from "./mediaList";
import { clearFilter, EmptyBin, FilterBar, SourceBar } from "./SourceBar";
import { layoutFor, useScrollBox, visibleRange } from "./window";

const SORT_LABEL: Record<SortKey, string> = {
  added: "ลำดับที่เพิ่ม",
  name: "ชื่อ",
  duration: "ยาวที่สุดก่อน",
  kind: "ชนิดไฟล์",
};
const KIND: Record<MediaKind, { icon: LucideIcon; label: string }> = {
  video: { icon: Video, label: "วิดีโอ" },
  audio: { icon: Music, label: "เสียง" },
  image: { icon: Image, label: "ภาพนิ่ง" },
};
/** ต้องตรงกับ p-3 */
const PADDING = 12;

export function MediaBrowser() {
  const media = useApp(browserMedia);
  const inProject = useApp((s) => s.view?.project.media);
  const { search, sort, filter, source, layout, selection, missing, anchor } = useApp();
  const [filtering, setFiltering] = useState(false);
  const filters = Object.values(filter).filter(Boolean).length;
  const used = useMemo(
    () => new Set(source ? inProject?.map((m) => m.path.toLowerCase()) : []),
    [source, inProject],
  );
  const [menu, setMenu] = useState<MenuRequest | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);
  const shown = useMemo(() => visibleMedia(media, search, sort, filter), [media, search, sort, filter]);
  const box = useRef<HTMLDivElement>(null);
  const view = useScrollBox(box, PADDING);
  const rows = layoutFor(layout, view.width);
  const range = visibleRange(rows, shown.length, view.top - PADDING, view.height);
  // ผลค้นหาหรือลำดับใหม่ต้องเริ่มดูจากต้น
  useLayoutEffect(() => {
    // scrollTo คืน Promise ใน WebView2 รุ่นใหม่ ห้ามส่งต่อให้ React
    void box.current?.scrollTo(0, 0);
  }, [search, sort, layout, filter, source]);

  const select = (e: MouseEvent, id: string) => {
    const keys = { ctrl: e.ctrlKey, shift: e.shiftKey };
    const order = shown.map((m) => m.id);
    useApp.setState({
      selection: nextSelection(order, selection, anchor, id, keys),
      clips: new Set(),
      anchor: e.shiftKey && anchor ? anchor : id,
    });
  };
  const openMenu = (e: MouseEvent, id: string | null) => {
    e.preventDefault();
    e.stopPropagation();
    if (id && !selection.has(id)) useApp.setState({ selection: new Set([id]), clips: new Set(), anchor: id });
    const items: MenuRequest["items"] = source
      ? id ? ["addToProject", "append", "reveal"] : ["addBin", "rescanBin", "removeBin"]
      : id ? ["append", "makeProxy", "relink", "reveal", "remove"] : ["import", "importFolder", "addBin"];
    setMenu({ x: e.clientX, y: e.clientY, items });
  };

  return (
    <section aria-label={source ? "ไฟล์ใน Smart Bin" : "ไฟล์ในโปรเจกต์"} className="flex h-full flex-col">
      <SourceBar />
      <div className="flex flex-wrap items-center gap-2 border-b border-line p-2">
        {source ? (
          <CommandButton id="addToProject" showLabel variant="primary" />
        ) : (
          <>
            <CommandButton id="import" showLabel variant="primary" />
            <CommandButton id="importFolder" />
          </>
        )}
        <label className="relative min-w-32 flex-1">
          <Search size={16} aria-hidden className="absolute top-2.5 left-3 text-muted" />
          <input
            type="search" value={search} placeholder="ค้นหาชื่อไฟล์" aria-label="ค้นหาชื่อไฟล์"
            onChange={(e) => useApp.setState({ search: e.target.value })}
            className="h-9 w-full rounded-md border border-line bg-base-bg pr-3 pl-9 text-sm"
          />
        </label>
        <select
          value={sort} aria-label="เรียงตาม" title="เรียงตาม"
          onChange={(e) => useApp.setState({ sort: e.target.value as SortKey })}
          className="h-9 rounded-md border border-line bg-base-bg px-2 text-sm"
        >
          {Object.entries(SORT_LABEL).map(([key, label]) => (
            <option key={key} value={key}>{source && key === "added" ? "ตามโฟลเดอร์" : label}</option>
          ))}
        </select>
        <Button
          variant="quiet" aria-pressed={filtering} title="ตัวกรอง"
          aria-label={filters > 0 ? `ตัวกรอง ใช้อยู่ ${filters}` : "ตัวกรอง"}
          className={`px-2 ${filters > 0 ? "text-accent" : filtering ? "" : "text-muted"} ${filtering ? "bg-raised" : ""}`}
          onClick={() => setFiltering(!filtering)}
        >
          <ListFilter size={18} aria-hidden />{filters > 0 && filters}
        </Button>
        <div role="group" aria-label="รูปแบบการแสดง" className="flex">
          <LayoutButton value="grid" icon={LayoutGrid} label="แบบภาพ" />
          <LayoutButton value="list" icon={List} label="แบบรายการ" />
        </div>
      </div>
      {filtering && <FilterBar media={media} />}
      <ImportBar />
      <ProxyBar />
      <MissingBar />

      <div
        ref={box}
        className="min-h-0 flex-1 overflow-auto p-3 [scrollbar-gutter:stable]"
        onContextMenu={(e) => openMenu(e, null)}
        onClick={(e) => {
          if (e.target instanceof Element && e.target.closest("button")) return;
          useApp.setState({ selection: new Set(), clips: new Set(), anchor: null });
        }}
      >
        {media.length === 0 ? (
          source ? <EmptyBin /> : <EmptyProject />
        ) : shown.length === 0 ? (
          <div className="grid h-full place-content-center justify-items-center gap-3 text-sm text-muted">
            <p>{filters > 0 ? "ไม่มีไฟล์ที่ตรงกับคำค้นหาและตัวกรอง" : `ไม่พบไฟล์ที่ชื่อมี "${search}"`}</p>
            <Button onClick={clearFilter}>{filters > 0 ? "ล้างคำค้นหาและตัวกรอง" : "ล้างคำค้นหา"}</Button>
          </div>
        ) : (
          <ul
            className="grid"
            style={{
              gridTemplateColumns: `repeat(${rows.columns}, minmax(0, 1fr))`,
              gridAutoRows: rows.row, gap: rows.gap, paddingTop: range.before, paddingBottom: range.after,
            }}
          >
            {shown.slice(range.from, range.to).map((m, i) => (
              <MediaItem
                key={m.id} media={m} position={range.from + i + 1} total={shown.length} layout={layout} selected={selection.has(m.id)} missing={missing.has(m.id)}
                used={used.has(m.path.toLowerCase())}
                onDrag={(e) => dragToTimeline(e, m.id)}
                onSelect={(e) => select(e, m.id)} onMenu={(e) => openMenu(e, m.id)}
              />
            ))}
          </ul>
        )}
      </div>
      {menu && <ContextMenu request={menu} onClose={closeMenu} />}
    </section>
  );
}

const DRAG_PIXELS = 5;

/** HTML5 drag-and-drop ใช้ไม่ได้บน Windows เมื่อเปิดรับไฟล์จาก Explorer จึงตามเมาส์เอง */
function dragToTimeline(e: PointerEvent, id: string) {
  if (e.button !== 0) return;
  const { clientX, clientY } = e;
  const stop = new AbortController();
  const { signal } = stop;
  const end = () => {
    stop.abort();
    useTimeline.setState({ mediaDrag: null });
  };
  addEventListener("pointermove", (move) => {
    if (!useTimeline.getState().mediaDrag) {
      if (Math.hypot(move.clientX - clientX, move.clientY - clientY) < DRAG_PIXELS) return;
      if (!useApp.getState().selection.has(id)) {
        useApp.setState({ selection: new Set([id]), clips: new Set(), anchor: id });
      }
    }
    const ids = [...useApp.getState().selection];
    useTimeline.setState({ mediaDrag: { ids, x: move.clientX, y: move.clientY } });
  }, { signal });
  addEventListener("pointerup", (up) => {
    const dragging = useTimeline.getState().mediaDrag !== null;
    end();
    if (dragging && isOverTimeline(up.clientX, up.clientY)) {
      void actions.placeSelected(frameAtX(up.clientX), trackAt(up.clientX, up.clientY));
    }
  }, { signal });
  addEventListener("pointercancel", end, { signal });
  addEventListener("keydown", (key) => {
    if (key.key !== "Escape") return;
    key.preventDefault();
    end();
  }, { signal, capture: true });
}

function LayoutButton({ value, icon: Icon, label }: { value: "grid" | "list"; icon: LucideIcon; label: string }) {
  const active = useApp((s) => s.layout === value);
  return (
    <Button
      variant="quiet" aria-pressed={active} aria-label={label} title={label}
      className={`w-9 px-0 ${active ? "bg-raised" : "text-muted"}`}
      onClick={() => useApp.setState({ layout: value })}
    >
      <Icon size={18} aria-hidden />
    </Button>
  );
}

function ImportBar() {
  const importing = useApp((s) => s.importing);
  if (!importing) return null;
  return (
    <div className="flex items-center gap-3 border-b border-line px-3 py-2 text-sm">
      <span>{importing.total === 0 ? "กำลังค้นหาไฟล์" : `กำลังอ่านไฟล์ ${importing.done} จาก ${importing.total}`}</span>
      <progress value={importing.done} max={importing.total || 1} aria-label="ความคืบหน้าการนำเข้า" className="h-1.5 flex-1" />
      <Button onClick={() => void actions.cancelImport()}>ยกเลิก</Button>
    </div>
  );
}

function ProxyBar() {
  const job = usePreferences((s) => s.proxies.current);
  const waiting = usePreferences((s) => s.proxies.waiting);
  if (!job) return null;
  return (
    <div className="flex items-center gap-3 border-b border-line px-3 py-2 text-sm">
      <span className="min-w-0 truncate" title={job.path}>
        {`กำลังสร้าง Proxy ${job.percent}%${waiting > 0 ? ` · รออีก ${waiting}` : ""}`}
      </span>
      <progress value={job.percent} max={100} aria-label="ความคืบหน้าการสร้าง Proxy" className="h-1.5 min-w-8 flex-1" />
      <Button onClick={() => void preferences.cancelProxies()}>ยกเลิก</Button>
    </div>
  );
}

function MissingBar() {
  const missing = useApp((s) => s.missing);
  const [first] = missing;
  if (!first) return null;
  return (
    <div className="flex items-center gap-2 border-b border-line px-3 py-2 text-sm">
      <FileWarning size={16} aria-hidden className="shrink-0 text-bad" />
      <span className="flex-1">ไม่พบ {missing.size} ไฟล์ที่ตำแหน่งเดิม</span>
      <Button onClick={() => void actions.relink(first)}>ค้นหาไฟล์</Button>
    </div>
  );
}

function EmptyProject() {
  return (
    <div className="grid h-full place-content-center justify-items-center gap-3 rounded-lg border border-dashed border-line p-8 text-center">
      <p className="text-lg font-semibold">ลากไฟล์มาวางที่นี่เพื่อเริ่ม</p>
      <p className="max-w-[45ch] text-sm text-muted">
        ใช้ได้ทั้งวิดีโอ เสียง และภาพ โปรแกรมจะไม่คัดลอกหรือแก้ไขไฟล์ต้นฉบับของคุณ
      </p>
      <div className="flex flex-wrap justify-center gap-2">
        <CommandButton id="import" showLabel variant="primary" />
        <CommandButton id="importFolder" showLabel variant="normal" />
      </div>
    </div>
  );
}

function MediaItem({ media, position, total, layout, selected, missing, used, onDrag, onSelect, onMenu }: {
  media: MediaRef;
  position: number;
  total: number;
  layout: "grid" | "list";
  selected: boolean;
  missing: boolean;
  /** ไฟล์ใน Smart Bin ที่อยู่ในโปรเจกต์แล้ว */
  used: boolean;
  onDrag: (e: PointerEvent) => void;
  onSelect: (e: MouseEvent) => void;
  onMenu: (e: MouseEvent) => void;
}) {
  const { info, path } = media;
  const proxy = usePreferences((s) => info.kind === "video" && s.proxies.ready.includes(media.fingerprint));
  const name = fileName(path);
  const size = info.video && `${info.video.width}×${info.video.height}`;
  const rate = info.kind === "video" && info.video?.frameRate && `${formatFrameRate(info.video.frameRate)} fps`;
  const facts = [size, rate].filter(Boolean).join(" · ") || KIND[info.kind].label;
  const duration = info.duration === null ? null : formatDuration(info.duration);
  const grid = layout === "grid";

  return (
    <li aria-posinset={position} aria-setsize={total}>
      <button
        type="button" aria-pressed={selected} title={path} onPointerDown={onDrag} onClick={onSelect}
        onDoubleClick={() => void actions.placeSelected(null)} onContextMenu={onMenu}
        className={`w-full rounded-md text-left text-sm outline-2 -outline-offset-2 ${selected ? "bg-raised outline-accent" : "outline-transparent hover:bg-panel focus-visible:outline-accent"} ${grid ? "p-1.5" : "flex items-center gap-3 px-2 py-1.5"}`}
      >
        <Picture media={media} className={grid ? "aspect-video w-full" : "h-10 w-18 shrink-0"}>
          {used && (
            <span role="img" aria-label="อยู่ในโปรเจกต์แล้ว" title="อยู่ในโปรเจกต์แล้ว" className="absolute top-1 left-1 rounded-full bg-black/75 p-0.5 text-accent">
              <CircleCheck size={16} aria-hidden />
            </span>
          )}
          {grid && proxy && (
            <span title="มี Proxy แล้ว" className="absolute bottom-1 left-1 rounded bg-black/75 px-1.5 text-xs">Proxy</span>
          )}
          {grid && duration && <span className="absolute right-1 bottom-1 rounded bg-black/75 px-1.5 text-xs tabular-nums">{duration}</span>}
        </Picture>
        <span className={grid ? "mt-1.5 block truncate px-0.5" : "min-w-0 flex-1 truncate"}>{name}</span>
        {missing ? (
          <span className="flex items-center gap-1 px-0.5 text-xs text-bad">
            <FileWarning size={14} aria-hidden /> ไม่พบไฟล์
          </span>
        ) : (
          <span className={`px-0.5 text-xs text-muted ${grid ? "block truncate" : "w-32 truncate text-right"}`}>{facts}</span>
        )}
        {!grid && <span className="w-16 text-right text-xs text-muted tabular-nums">{duration}</span>}
      </button>
    </li>
  );
}

export function Picture({ media, className, children }: {
  media: MediaRef;
  className: string;
  children?: React.ReactNode;
}) {
  const thumbnail = useThumbnail(media);
  const Icon = KIND[media.info.kind].icon;
  return (
    <span className={`relative grid place-items-center overflow-hidden rounded bg-black ${className}`}>
      {thumbnail.state === "ready" ? (
        <img src={thumbnail.url} alt="" draggable={false} className="h-full w-full object-contain" />
      ) : (
        <Icon size={22} aria-hidden className={`text-muted ${thumbnail.state === "loading" ? "animate-pulse" : ""}`} />
      )}
      {children}
    </span>
  );
}
