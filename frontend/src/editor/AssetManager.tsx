import { ArrowLeft, ImageIcon, Mic, Play, Trash2, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { Button } from "../components/Button";
import type { AssetFile } from "../generated/AssetFile";
import type { AssetList } from "../generated/AssetList";
import type { RecycleReport } from "../generated/RecycleReport";
import { api } from "../services/api";
import { toUserError } from "../services/errors";
import { fileName, formatDate, formatSize } from "../services/format";
import { actions } from "../stores/app";
import { player } from "../stores/player";

const total = (files: AssetFile[]) => formatSize(files.reduce((sum, f) => sum + f.sizeBytes, 0));

/** โปรเจกต์ที่จะขาดไฟล์ถ้าลบ ใช้บน Timeline สำคัญกว่าแค่อยู่ในรายการ */
function usage(file: AssetFile): string {
  const placed = file.used.filter((u) => u.onTimeline);
  if (placed.length > 0) return `ใช้บน Timeline ของ ${placed.map((u) => u.project).join(", ")}`;
  if (file.used.length > 0) return `อยู่ในรายการไฟล์ของ ${file.used.map((u) => u.project).join(", ")} แต่ไม่ได้วาง`;
  return "ไม่ได้ใช้";
}

function groups(files: AssetFile[]) {
  const found = new Map<string, AssetFile[]>();
  for (const file of files) {
    const title = file.owner === null
      ? "สร้างก่อนบันทึกโปรเจกต์"
      : file.ownerMissing ? `${file.owner} (ไม่พบไฟล์โปรเจกต์)` : file.owner;
    found.set(title, [...(found.get(title) ?? []), file]);
  }
  return [...found];
}

/** เลือกเสียงที่อัดและภาพนิ่งที่ไม่ใช้แล้ว ย้ายไป Recycle Bin จึงกู้คืนได้ */
export function AssetManager({ onBack }: { onBack: () => void }) {
  const [list, setList] = useState<AssetList | null>(null);
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [shown, setShown] = useState<string | null>(null);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [report, setReport] = useState<RecycleReport | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = async () => {
    try {
      setList(await api.projectAssets());
    } catch (e) {
      setError(toUserError(e).message);
    }
  };
  useEffect(() => void load(), []);

  const files = list?.files ?? [];
  const unused = files.filter((f) => f.used.length === 0);
  const picked = files.filter((f) => chosen.has(f.path));
  const needed = picked.filter((f) => f.used.length > 0);
  const choose = (next: ReadonlySet<string>) => {
    setChosen(next);
    setAsking(false);
  };
  const toggle = (path: string) => {
    const next = new Set(chosen);
    if (!next.delete(path)) next.add(path);
    choose(next);
  };
  const recycle = async () => {
    setBusy(true);
    setError(null);
    setShown(null);
    try {
      setReport(await actions.recycleAssets(picked.map((f) => f.path)));
      choose(new Set());
      await load();
    } catch (e) {
      setError(toUserError(e).message);
    } finally {
      setBusy(false);
    }
  };
  const allUnused = unused.length > 0 && unused.every((f) => chosen.has(f.path));

  return (
    <section aria-label="เสียงที่อัดและภาพนิ่ง" className="flex h-full flex-col text-sm">
      <div className="flex items-center gap-2">
        <Button variant="quiet" className="-ml-3" onClick={onBack} autoFocus><ArrowLeft size={18} aria-hidden />กลับ</Button>
        <span className="min-w-0 flex-1 truncate text-muted">{list ? `${files.length} ไฟล์ · ${total(files)}` : "กำลังค้นหาไฟล์"}</span>
        <Button title="ตรวจจากโปรเจกต์ที่เคยเปิดหรือบันทึกในเครื่องนี้" disabled={unused.length === 0 || busy} onClick={() => choose(allUnused ? new Set() : new Set(unused.map((f) => f.path)))}>
          {allUnused ? "ไม่เลือก" : `เลือกที่ไม่ได้ใช้ (${unused.length})`}
        </Button>
      </div>
      {list && list.unread.length > 0 && (
        <p role="alert" className="mt-2 text-xs text-accent">{`อ่านโปรเจกต์ ${list.unread.join(", ")} ไม่ได้ จึงบอกไม่ได้ว่าใช้ไฟล์ไหนอยู่`}</p>
      )}
      <div className="mt-2 -mr-3 min-h-0 flex-1 overflow-y-auto pr-3">
        {list && files.length === 0 && <p className="py-10 text-center text-muted">ไม่มีเสียงที่อัดหรือภาพนิ่งแล้ว</p>}
        {groups(files).map(([title, group]) => (
          <section key={title} aria-label={title} className="mb-4">
            <h4 className="sticky top-0 z-10 truncate bg-panel py-1 text-xs text-muted" title={title}>{title}</h4>
            <ul>
              {group.map((file) => (
                <li key={file.path} className={`rounded-md px-2 py-1.5 ${chosen.has(file.path) ? "bg-raised" : "hover:bg-raised/50"}`}>
                  <div className="flex items-center gap-3">
                    <label className="flex min-w-0 flex-1 cursor-pointer items-center gap-3">
                      <input
                        type="checkbox" checked={chosen.has(file.path)} disabled={busy} aria-label={fileName(file.path)}
                        className="size-4 shrink-0 accent-accent" onChange={() => toggle(file.path)}
                      />
                      {file.kind === "voice" ? <Mic size={16} aria-hidden className="shrink-0 text-muted" /> : <ImageIcon size={16} aria-hidden className="shrink-0 text-muted" />}
                      <span className="min-w-0">
                        <span className="block truncate" title={file.path}>{fileName(file.path)}</span>
                        <span className="block truncate text-xs text-muted" title={usage(file)}>
                          {`${formatDate(file.modifiedAt)} · ${formatSize(file.sizeBytes)} · `}
                          <span className={file.used.length > 0 ? "text-ink" : ""}>{usage(file)}</span>
                        </span>
                      </span>
                    </label>
                    <Button
                      variant="quiet" className="w-9 px-0 text-muted" aria-expanded={shown === file.path}
                      aria-label={`${file.kind === "voice" ? "ฟัง" : "ดู"} ${fileName(file.path)}`} title={file.kind === "voice" ? "ฟัง" : "ดู"}
                      onClick={() => setShown(shown === file.path ? null : file.path)}
                    >
                      {shown === file.path ? <X size={16} aria-hidden /> : <Play size={16} aria-hidden />}
                    </Button>
                  </div>
                  {shown === file.path && <Preview file={file} />}
                </li>
              ))}
            </ul>
          </section>
        ))}
      </div>
      <div className="mt-2" aria-live="polite">
        {error && <p className="text-bad">{error}</p>}
        {report && picked.length === 0 && (
          <>
            {report.moved > 0 && <p>{`ย้าย ${report.moved} ไฟล์ไป Recycle Bin แล้ว กู้คืนได้จากที่นั่น`}</p>}
            {report.failed.map((f) => <p key={f.path} className="truncate text-bad" title={f.path}>{`${fileName(f.path)}: ${f.reason}`}</p>)}
          </>
        )}
        {asking && (
          <p role="alert" className="mb-2">
            {`${needed.length} ไฟล์ยังอยู่ใน ${[...new Set(needed.flatMap((f) => f.used.map((u) => u.project)))].join(", ")} ถ้าย้าย โปรเจกต์นั้นจะหาไฟล์ไม่พบ`}
          </p>
        )}
      </div>
      {picked.length > 0 && (
        <div className="flex items-center gap-2">
          <span className="min-w-0 flex-1">{`เลือก ${picked.length} ไฟล์ · ${total(picked)}`}</span>
          {asking && <Button autoFocus onClick={() => setAsking(false)}>ยกเลิก</Button>}
          <Button
            variant="primary" disabled={busy}
            onClick={() => (needed.length > 0 && !asking ? setAsking(true) : void recycle())}
          >
            <Trash2 size={16} aria-hidden />{asking ? "ย้ายอยู่ดี" : "ย้ายไป Recycle Bin"}
          </Button>
        </div>
      )}
    </section>
  );
}

function Preview({ file }: { file: AssetFile }) {
  const [url, setUrl] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    let made: string | null = null;
    if (file.kind === "voice") player.pause();
    api.assetContent(file.path).then(
      (bytes) => {
        if (!alive.current) return;
        made = URL.createObjectURL(new Blob([bytes], { type: file.kind === "voice" ? "audio/wav" : "image/png" }));
        setUrl(made);
      },
      (e) => alive.current && setError(toUserError(e).message),
    );
    return () => {
      alive.current = false;
      if (made) URL.revokeObjectURL(made);
    };
  }, [file.path, file.kind]);
  if (error) return <p className="py-2 text-bad">{error}</p>;
  if (!url) return <p className="py-2 text-muted">กำลังเปิดไฟล์</p>;
  return file.kind === "voice"
    ? <audio src={url} controls autoPlay aria-label={`เสียง ${fileName(file.path)}`} className="mt-2 h-10 w-full" />
    : <img src={url} alt={fileName(file.path)} className="mt-2 max-h-48 rounded" />;
}
