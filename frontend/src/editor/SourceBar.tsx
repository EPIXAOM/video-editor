import { TriangleAlert } from "lucide-react";
import { useMemo } from "react";
import { CommandButton } from "../components/Button";
import type { MediaRef } from "../generated/MediaRef";
import { fileName, formatFrameRate } from "../services/format";
import { useApp } from "../stores/app";
import { library } from "../stores/library";
import { type Filter, NO_FILTER } from "./mediaList";

const SELECT = "h-9 min-w-0 flex-1 rounded-md border border-line bg-base-bg px-2 text-sm";

/** เลือกว่าจะดูไฟล์ในโปรเจกต์หรือใน Smart Bin */
export function SourceBar() {
  const count = useApp((s) => s.view?.project.media.length ?? 0);
  const bins = useApp((s) => s.bins);
  const source = useApp((s) => s.source);
  const bin = bins.find((b) => b.id === source);
  return (
    <>
      <div className="flex items-center gap-1 border-b border-line p-2">
        <select
          value={source ?? ""} aria-label="แหล่งไฟล์" title={bin?.path ?? "แหล่งไฟล์"} className={SELECT}
          onChange={(e) => library.show(e.target.value || null)}
        >
          <option value="">{`ไฟล์ในโปรเจกต์ (${count})`}</option>
          {bins.length > 0 && (
            <optgroup label="Smart Bin">
              {bins.map((b) => (
                <option key={b.id} value={b.id}>
                  {`${fileName(b.path) || b.path} ${b.missing ? "(ไม่พบโฟลเดอร์)" : `(${b.count})`}`}
                </option>
              ))}
            </optgroup>
          )}
        </select>
        <CommandButton id="addBin" />
        {bin && <CommandButton id="rescanBin" />}
        {bin && <CommandButton id="removeBin" />}
      </div>
      {bin && (bin.pending > 0 || bin.unreadable > 0 || bin.tooMany) && (
        <p role="status" className="flex items-start gap-2 border-b border-line px-3 py-2 text-xs text-muted">
          {(bin.unreadable > 0 || bin.tooMany) && <TriangleAlert size={14} aria-hidden className="mt-0.5 shrink-0" />}
          {[
            bin.pending > 0 && `กำลังอ่านอีก ${bin.pending} ไฟล์`,
            bin.unreadable > 0 && `${bin.unreadable} ไฟล์อ่านไม่ได้ จึงไม่แสดง`,
            bin.tooMany && "โฟลเดอร์นี้มีไฟล์มากเกินไป แสดงเพียง 20,000 ไฟล์",
          ].filter(Boolean).join(" · ")}
        </p>
      )}
    </>
  );
}

export function EmptyBin() {
  const bin = useApp((s) => s.bins.find((b) => b.id === s.source));
  if (!bin) return null;
  const text = bin.missing
    ? "ไม่พบโฟลเดอร์นี้ อาจถูกย้ายหรือไดรฟ์ถูกถอด ถ้าโฟลเดอร์กลับมา ไฟล์จะแสดงเอง"
    : bin.pending > 0
      ? "กำลังอ่านไฟล์"
      : "ยังไม่มีไฟล์วิดีโอ เสียง หรือภาพ วางไฟล์ในโฟลเดอร์นี้แล้วจะแสดงที่นี่เอง";
  return (
    <div className="grid h-full place-content-center gap-2 p-6 text-center text-sm">
      <p className="mx-auto max-w-[45ch]">{text}</p>
      <p className="break-all text-muted">{bin.path}</p>
    </div>
  );
}

const CHOICES = {
  kind: { label: "ชนิด", all: "ทุกชนิด", options: { video: "วิดีโอ", audio: "เสียง", image: "ภาพนิ่ง" } },
  length: {
    label: "ความยาว", all: "ทุกความยาว",
    options: { s: "ไม่เกิน 10 วินาที", m: "10 วินาที ถึง 1 นาที", l: "1 ถึง 10 นาที", xl: "เกิน 10 นาที" },
  },
  size: {
    label: "ความละเอียด", all: "ทุกความละเอียด",
    options: { sd: "ต่ำกว่า HD", hd: "HD (720p)", fhd: "Full HD (1080p) ขึ้นไป", uhd: "4K ขึ้นไป" },
  },
};

export function FilterBar({ media }: { media: MediaRef[] }) {
  const filter = useApp((s) => s.filter);
  const rates = useMemo(() => {
    const found = media.flatMap((m) => (m.info.kind === "video" && m.info.video?.frameRate) || []);
    const names = new Set(found.map(formatFrameRate));
    // ค่าที่เลือกไว้ต้องยังเห็นอยู่ แม้เปลี่ยนไปดูโฟลเดอร์ที่ไม่มีอัตรานี้
    if (filter.rate) names.add(filter.rate);
    return Object.fromEntries([...names].sort((a, b) => Number(a) - Number(b)).map((r) => [` ${r}`, `${r} fps`]));
  }, [media, filter.rate]);
  const choose = (part: Partial<Filter>) => useApp.setState({ filter: { ...filter, ...part } });
  const all = { ...CHOICES, rate: { label: "เฟรมต่อวินาที", all: "ทุก frame rate", options: rates } };
  return (
    <div role="group" aria-label="ตัวกรอง" className="grid grid-cols-2 gap-2 border-b border-line p-2">
      {Object.entries(all).map(([key, { label, all, options }]) => (
        <select
          key={key} aria-label={label} title={label} className={SELECT}
          value={key === "rate" && filter.rate ? ` ${filter.rate}` : filter[key as keyof Filter]}
          onChange={(e) => choose({ [key]: e.target.value.trim() })}
        >
          <option value="">{all}</option>
          {Object.entries(options).map(([value, text]) => <option key={value} value={value}>{text}</option>)}
        </select>
      ))}
    </div>
  );
}

export const clearFilter = () => useApp.setState({ filter: NO_FILTER, search: "" });
