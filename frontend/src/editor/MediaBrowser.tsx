import { ChevronRight, CircleCheck, FileWarning, Folder as FolderIcon, FolderInput, FolderOpen, House, Image, type LucideIcon, Music, Plus, Search, SlidersHorizontal, Video } from "lucide-react";
import { type MouseEvent, type PointerEvent, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Button, CommandButton } from "../components/Button";
import { MenuButton } from "../components/MenuButton";
import { ContextMenu, type MenuRequest } from "../components/ContextMenu";
import type { Folder } from "../generated/Folder";
import type { MediaKind } from "../generated/MediaKind";
import type { MediaRef } from "../generated/MediaRef";
import { fileName, formatDuration, formatFrameRate } from "../services/format";
import { useThumbnail } from "../services/thumbnails";
import { actions, browserMedia, useApp } from "../stores/app";
import { preferences, usePreferences } from "../stores/preferences";
import { frameAtX, isOverTimeline, trackAt, useTimeline } from "../stores/timeline";
import { contents, destinations, filesIn, pathTo, type Tree, treeOf } from "./folders";
import { nextSelection, type SortKey, visibleMedia } from "./mediaList";
import { binPlace, PinBar, PinButton, pinEntry } from "./PinBar";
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
const NO_FOLDERS: Folder[] = [];

export function MediaBrowser() {
  const all = useApp(browserMedia);
  const folders = useApp((s) => (s.source === null ? s.view?.project.folders : s.binFolders) ?? NO_FOLDERS);
  const bin = useApp((s) => s.bins.find((b) => b.id === s.source));
  const inProject = useApp((s) => s.view?.project.media);
  const { search, sort, filter, source, layout, selection, missing, anchor, openFolder, openBinFolder, folders: chosenFolders, namingFolder } = useApp();
  const [filtering, setFiltering] = useState(false);
  const [searchOpen, setSearchOpen] = useState(false);
  const finding = searchOpen || search !== "";
  // ปิดช่องค้นหาแล้วคำค้นต้องหายไปด้วย ไม่อย่างนั้นไฟล์จะดูเหมือนหาย
  const setFinding = (open: boolean) => {
    setSearchOpen(open);
    if (!open) useApp.setState({ search: "" });
  };
  const filters = Object.values(filter).filter(Boolean).length;
  const used = useMemo(
    () => new Set(source ? inProject?.map((m) => m.path.toLowerCase()) : []),
    [source, inProject],
  );
  const [menu, setMenu] = useState<MenuRequest | null>(null);
  const closeMenu = useCallback(() => setMenu(null), []);
  const tree = useMemo(() => treeOf(folders), [folders]);
  const searching = search.trim() !== "" || filters > 0;
  const open = source ? openBinFolder : openFolder;
  const here = useMemo(() => contents(tree, all, open, searching), [tree, all, open, searching]);
  const { media } = here;
  // โฟลเดอร์อยู่ก่อนไฟล์เสมอ เหมือน Explorer ตัวกรองเป็นค่าของไฟล์ จึงไม่แสดงโฟลเดอร์ตอนกรอง
  const shownFolders = useMemo(
    () => (filters > 0 ? NO_FOLDERS : here.folders.filter((f) => f.name.toLocaleLowerCase().includes(search.trim().toLocaleLowerCase()))),
    [here, filters, search],
  );
  const files = useMemo(() => visibleMedia(media, search, sort, filter), [media, search, sort, filter]);
  const shown = useMemo(() => [...shownFolders, ...files], [shownFolders, files]);
  const box = useRef<HTMLDivElement>(null);
  const view = useScrollBox(box, PADDING);
  const rows = layoutFor(layout, view.width);
  const range = visibleRange(rows, shown.length, view.top - PADDING, view.height);
  // ผลค้นหาหรือลำดับใหม่ต้องเริ่มดูจากต้น
  useLayoutEffect(() => {
    // scrollTo คืน Promise ใน WebView2 รุ่นใหม่ ห้ามส่งต่อให้ React
    void box.current?.scrollTo(0, 0);
  }, [search, sort, layout, filter, source, open]);

  const select = (e: MouseEvent, id: string) => {
    const keys = { ctrl: e.ctrlKey, shift: e.shiftKey };
    const order = shown.map((m) => m.id);
    const next = [...nextSelection(order, new Set([...selection, ...chosenFolders]), anchor, id, keys)];
    useApp.setState({
      selection: new Set(next.filter((i) => !tree.byId.has(i))),
      folders: new Set(next.filter((i) => tree.byId.has(i))),
      clips: new Set(),
      anchor: e.shiftKey && anchor ? anchor : id,
    });
  };
  const openMenu = (e: MouseEvent, id: string | null) => {
    e.preventDefault();
    e.stopPropagation();
    const chosen = id === null ? undefined : tree.byId.get(id);
    const folder = chosen !== undefined;
    const pin = chosen && pinEntry(bin ? binPlace(bin.id, bin.path, chosen) : { source: null, folder: chosen.id, name: chosen.name });
    if (id && !selection.has(id) && !chosenFolders.has(id)) selectOnly(id, folder);
    const items: MenuRequest["items"] = source
      ? folder ? [{ label: "เปิดโฟลเดอร์", icon: FolderOpen, run: () => actions.goToFolder(id) }, ...(pin ? [pin] : []), "addToProject"]
      : id ? ["addToProject", "append", "reveal"] : [...(bin ? [pinEntry(binPlace(bin.id, bin.path, tree.byId.get(open ?? "") ?? null))] : []), "addBin", "rescanBin", "removeBin"]
      : folder ? [
        { label: "เปิดโฟลเดอร์", icon: FolderOpen, run: () => actions.goToFolder(id) },
        ...(pin ? [pin] : []), "renameFolder", "dissolveFolder", "remove", ...moves(tree, open),
      ]
      : id ? ["append", "makeProxy", "relink", "reveal", "remove", ...moves(tree, open)] : ["newFolder", "import", "importFolder", "addBin"];
    setMenu({ x: e.clientX, y: e.clientY, items });
  };

  const viewMenu = (): MenuRequest["items"] => [
    { heading: "เรียงตาม" },
    ...Object.entries(SORT_LABEL).map(([key, text]) => ({
      label: source && key === "added" ? "ตามโฟลเดอร์" : text, checked: sort === key, run: () => useApp.setState({ sort: key as SortKey }),
    })),
    { heading: "การแสดง" },
    { label: "แบบภาพ", checked: layout === "grid", run: () => useApp.setState({ layout: "grid" }) },
    { label: "แบบรายการ", checked: layout === "list", run: () => useApp.setState({ layout: "list" }) },
    { heading: "กรองไฟล์" },
    { label: "แสดงตัวกรอง", checked: filtering, run: () => setFiltering(!filtering) },
  ];

  return (
    <section aria-label={source ? "ไฟล์ใน Smart Bin" : "ไฟล์ในโปรเจกต์"} className="flex h-full flex-col">
      <SourceBar
        before={
          <MenuButton label="เพิ่มไฟล์หรือโฟลเดอร์" variant="primary" className="pl-2" items={() => addMenu(source !== null)}>
            <Plus size={18} aria-hidden />เพิ่ม
          </MenuButton>
        }
        after={
          <>
            <Button
              variant="quiet" aria-pressed={finding} aria-label="ค้นหา" title="ค้นหาชื่อไฟล์"
              className={`w-9 px-0 ${finding ? "bg-raised" : "text-muted"}`}
              onClick={() => setFinding(!finding)}
            >
              <Search size={18} aria-hidden />
            </Button>
            <MenuButton
              label={filters > 0 ? `มุมมอง ใช้ตัวกรองอยู่ ${filters}` : "มุมมอง"} items={viewMenu}
              className={`min-w-9 px-2 ${filters > 0 ? "text-accent" : "text-muted"}`}
            >
              <SlidersHorizontal size={18} aria-hidden />{filters > 0 && filters}
            </MenuButton>
          </>
        }
      />
      {finding && (
        <label className="relative mx-2 mb-2 block">
          <Search size={16} aria-hidden className="absolute top-2.5 left-3 text-muted" />
          <input
            type="search" autoFocus value={search} placeholder="ค้นหาชื่อไฟล์" aria-label="ค้นหาชื่อไฟล์"
            onChange={(e) => useApp.setState({ search: e.target.value })}
            onKeyDown={(e) => {
              if (e.key === "Escape") setFinding(false);
            }}
            className="h-9 w-full rounded-md border border-line bg-base-bg pr-3 pl-9 text-sm"
          />
        </label>
      )}
      <PinBar />
      {filtering && <FilterBar media={all} />}
      {open !== null && <Crumbs root={bin ? fileName(bin.path) || bin.path : "ไฟล์ทั้งหมด"} source={source} path={pathTo(tree, open)} />}
      <ImportBar />
      <ProxyBar />
      <MissingBar />

      <div
        ref={box}
        className="min-h-0 flex-1 overflow-auto p-3 [scrollbar-gutter:stable]"
        onContextMenu={(e) => openMenu(e, null)}
        onClick={(e) => {
          if (e.target instanceof Element && e.target.closest("button, input")) return;
          useApp.setState({ selection: new Set(), folders: new Set(), clips: new Set(), anchor: null });
        }}
      >
        {!searching && shown.length === 0 ? (
          source ? <EmptyBin /> : open ? <EmptyFolder /> : <EmptyProject />
        ) : shown.length === 0 ? (
          <div className="grid h-full place-content-center justify-items-center gap-3 text-sm text-muted">
            <p>{filters > 0 ? "ไม่มีไฟล์ที่ตรงกับคำค้นหาและตัวกรอง" : `ไม่พบไฟล์หรือโฟลเดอร์ที่ชื่อมี "${search}"`}</p>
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
            {shown.slice(range.from, range.to).map((m, i) => ("parent" in m ? (
              <FolderItem
                key={m.id} folder={m} tree={tree} position={range.from + i + 1} total={shown.length} layout={layout}
                selected={chosenFolders.has(m.id)} naming={namingFolder === m.id}
                onDrag={(e) => dragItems(e, m.id, true)} onSelect={(e) => select(e, m.id)} onMenu={(e) => openMenu(e, m.id)}
              />
            ) : (
              <MediaItem
                key={m.id} media={m} position={range.from + i + 1} total={shown.length} layout={layout} selected={selection.has(m.id)} missing={missing.has(m.id)}
                used={used.has(m.path.toLowerCase())}
                onDrag={(e) => dragItems(e, m.id, false)}
                onSelect={(e) => select(e, m.id)} onMenu={(e) => openMenu(e, m.id)}
              />
            )))}
          </ul>
        )}
      </div>
      {source && selection.size + chosenFolders.size > 0 && (
        <div className="grid border-t border-line p-2"><CommandButton id="addToProject" showLabel variant="primary" /></div>
      )}
      {menu && <ContextMenu request={menu} onClose={closeMenu} />}
    </section>
  );
}

const addMenu = (inBin: boolean): MenuRequest["items"] =>
  inBin
    ? ["import", "importFolder", "addBin", { heading: "Smart Bin นี้" }, "rescanBin", "removeBin"]
    : ["import", "importFolder", "newFolder", "addBin"];

const selectOnly = (id: string, folder: boolean) =>
  useApp.setState({
    selection: new Set(folder ? [] : [id]), folders: new Set(folder ? [id] : []), clips: new Set(), anchor: id,
  });

const label = (path: Folder[]) => path.map((f) => f.name).join(" › ");

/** ทางเลือกแทนการลาก สำหรับปลายทางที่ไม่เห็นบนจอ */
function moves(tree: Tree, open: string | null): MenuRequest["items"] {
  const to = destinations(tree, useApp.getState().folders, open);
  if (to.length === 0 && open === null) return [];
  return [
    { heading: "ย้ายไปที่" },
    ...(open === null ? [] : [{ label: "ชั้นนอกสุด", icon: House, run: () => void actions.moveSelected(null) }]),
    ...to.slice(0, MAX_MOVES).map((f) => ({ label: label(pathTo(tree, f.id)), icon: FolderInput, run: () => void actions.moveSelected(f.id) })),
  ];
}
/** เมนูยาวกว่านี้หาไม่เจอ ลากหรือค้นหาเร็วกว่า */
const MAX_MOVES = 40;

/** ทางกลับไปชั้นนอก วางไฟล์บนชื่อเพื่อย้ายไปชั้นนั้นได้ */
function Crumbs({ root, source, path }: { root: string; source: string | null; path: Folder[] }) {
  const over = useTimeline((s) => s.mediaDrag?.over ?? null);
  const steps = [{ id: null, name: root }, ...path];
  const here = path.at(-1);
  return (
    <div className="flex items-center border-b border-line px-2 py-1 text-sm">
      <nav aria-label="ตำแหน่งโฟลเดอร์" className="flex min-w-0 flex-1 flex-wrap items-center">
        {steps.map((f, i) => {
          const last = i === steps.length - 1;
          return (
            <span key={f.id} className="flex min-w-0 items-center">
              {i > 0 && <ChevronRight size={14} aria-hidden className="shrink-0 text-muted" />}
              <button
                type="button" data-folder={last ? undefined : (f.id ?? "")} aria-current={last ? "location" : undefined} title={f.name}
                onClick={() => actions.goToFolder(f.id)}
                className={`max-w-48 truncate rounded px-1.5 py-1 hover:bg-raised ${last ? "" : "text-muted"} ${!last && over === (f.id ?? "") ? "bg-raised outline-2 outline-accent" : ""}`}
              >
                {f.name}
              </button>
            </span>
          );
        })}
      </nav>
      {here && <PinButton source={source} folder={here.id} name={here.name} />}
    </div>
  );
}

function EmptyFolder() {
  return (
    <div className="grid h-full place-content-center justify-items-center gap-3 rounded-lg border border-dashed border-line p-8 text-center text-sm">
      <p className="font-semibold">โฟลเดอร์นี้ยังว่าง</p>
      <p className="max-w-[45ch] text-muted">ลากไฟล์มาวางที่นี่เพื่อนำเข้า หรือกลับไปชั้นนอกแล้วลากไฟล์ในโปรเจกต์มาวางบนโฟลเดอร์</p>
    </div>
  );
}

function FolderItem({ folder, tree, position, total, layout, selected, naming, onDrag, onSelect, onMenu }: {
  folder: Folder;
  tree: Tree;
  position: number;
  total: number;
  layout: "grid" | "list";
  selected: boolean;
  naming: boolean;
  onDrag: (e: PointerEvent) => void;
  onSelect: (e: MouseEvent) => void;
  onMenu: (e: MouseEvent) => void;
}) {
  const over = useTimeline((s) => s.mediaDrag?.over === folder.id);
  const inner = tree.inside.get(folder.id)?.length ?? 0;
  const files = useMemo(() => filesIn(tree, folder.id), [tree, folder.id]);
  const facts = [`${files} ไฟล์`, inner > 0 && `${inner} โฟลเดอร์`].filter(Boolean).join(" · ");
  const grid = layout === "grid";
  const frame = `w-full rounded-md text-left text-sm outline-2 -outline-offset-2 ${selected || over ? "bg-raised outline-accent" : "outline-transparent hover:bg-panel focus-visible:outline-accent"} ${grid ? "p-1.5" : "flex items-center gap-3 px-2 py-1.5"}`;
  const picture = (
    <span className={`grid place-items-center rounded bg-panel text-accent ${grid ? "aspect-video w-full" : "h-10 w-18 shrink-0"}`}>
      <FolderIcon size={grid ? 40 : 22} aria-hidden fill="currentColor" fillOpacity={0.25} />
    </span>
  );
  return (
    <li aria-posinset={position} aria-setsize={total}>
      {naming ? (
        <div className={frame}>
          {picture}
          <FolderName folder={folder} className={grid ? "mt-1" : "flex-1"} />
        </div>
      ) : (
        <button
          type="button" data-folder={folder.id} aria-pressed={selected} aria-label={`โฟลเดอร์ ${folder.name}`} title={`${folder.name} (ดับเบิลคลิกเพื่อเปิด)`}
          onPointerDown={onDrag} onClick={onSelect} onContextMenu={onMenu} onDoubleClick={() => actions.goToFolder(folder.id)}
          onKeyDown={(e) => {
            if (e.key !== "Enter") return;
            e.preventDefault();
            actions.goToFolder(folder.id);
          }}
          className={frame}
        >
          {picture}
          <span className={grid ? "mt-1.5 block" : "min-w-0 flex-1"}>
            <span className="block truncate px-0.5">{folder.name}</span>
            <span className="block truncate px-0.5 text-xs text-muted">{facts}</span>
          </span>
        </button>
      )}
    </li>
  );
}

/** Enter หรือคลิกที่อื่นคือใช้ชื่อนี้ Esc คือคงชื่อเดิม */
function FolderName({ folder, className }: { folder: Folder; className: string }) {
  const input = useRef<HTMLInputElement>(null);
  const done = useRef(false);
  useEffect(() => input.current?.select(), []);
  const finish = (name: string) => {
    if (done.current) return;
    done.current = true;
    void actions.renameFolder(folder.id, name);
  };
  return (
    <input
      ref={input} autoFocus defaultValue={folder.name} maxLength={255} aria-label="ชื่อโฟลเดอร์"
      className={`h-8 w-full min-w-0 rounded-md border border-line bg-base-bg px-2 ${className}`}
      onKeyDown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") finish(e.currentTarget.value);
        if (e.key === "Escape") finish(folder.name);
      }}
      onBlur={(e) => finish(e.currentTarget.value)}
    />
  );
}

const DRAG_PIXELS = 5;

/** โฟลเดอร์ใต้เมาส์ที่วางได้ "" คือชั้นนอกสุด */
function folderAt(x: number, y: number): string | null {
  const id = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-folder]")?.dataset.folder;
  return id === undefined || useApp.getState().folders.has(id) ? null : id;
}

/** HTML5 drag-and-drop ใช้ไม่ได้บน Windows เมื่อเปิดรับไฟล์จาก Explorer จึงตามเมาส์เอง */
function dragItems(e: PointerEvent, id: string, folder: boolean) {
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
      const { selection, folders } = useApp.getState();
      if (!selection.has(id) && !folders.has(id)) selectOnly(id, folder);
    }
    const { selection, folders, source } = useApp.getState();
    const [x, y] = [move.clientX, move.clientY];
    const over = source === null ? folderAt(x, y) : null;
    useTimeline.setState({ mediaDrag: { ids: [...selection], folders: folders.size, x, y, over } });
  }, { signal });
  addEventListener("pointerup", (up) => {
    const drag = useTimeline.getState().mediaDrag;
    end();
    if (!drag) return;
    if (drag.over !== null) void actions.moveSelected(drag.over || null);
    else if (isOverTimeline(up.clientX, up.clientY)) {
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
        <span className={grid ? "mt-1.5 block" : "min-w-0 flex-1"}>
          <span className="block truncate px-0.5">{name}</span>
          {missing ? (
            <span className="flex items-center gap-1 px-0.5 text-xs text-bad">
              <FileWarning size={14} aria-hidden /> ไม่พบไฟล์
            </span>
          ) : (
            <span className="block truncate px-0.5 text-xs text-muted">{facts}</span>
          )}
        </span>
        {!grid && <span className="w-12 shrink-0 text-right text-xs text-muted tabular-nums">{duration}</span>}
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
