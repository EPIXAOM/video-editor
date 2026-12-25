import { Pencil, Replace, Trash2 } from "lucide-react";
import { type CSSProperties, useEffect } from "react";
import { CommandButton } from "../components/Button";
import type { Text } from "../generated/Text";
import type { Title } from "../generated/Title";
import { useApp } from "../stores/app";
import { texts, useText } from "../stores/text";
import { KeyButton } from "./ParamRow";

/** แบบข้อความ คลิกเพื่อวางที่ Playhead หรือใช้รูปแบบกับข้อความที่เลือกไว้ */
export function TitleBrowser() {
  const titles = useText((s) => s.titles);
  const project = useApp((s) => s.view?.project);
  const chosen = useApp((s) => s.clips);
  const { width, height } = project?.settings ?? {};
  // ขนาดในรายการขึ้นกับขนาดภาพของโปรเจกต์
  useEffect(() => void texts.loadTitles(), [width, height]);
  const ids = (project?.tracks ?? []).flatMap((t) => t.clips).filter((c) => c.text && chosen.has(c.id)).map((c) => c.id);
  const list = (own: boolean) => titles?.filter((t) => (t.id !== null) === own) ?? [];
  return (
    <section aria-label="แบบข้อความ" className="flex h-full flex-col bg-panel text-sm">
      <div className="border-b border-line p-2"><CommandButton id="addText" showLabel variant="normal" /></div>
      <p className="border-b border-line px-3 py-2 text-xs text-muted">
        คลิกแบบเพื่อวางที่ Playhead แล้วพิมพ์ข้อความทางขวา
      </p>
      <div className="min-h-0 flex-1 overflow-auto p-3">
        <List title="แบบสำเร็จรูป" titles={list(false)} ids={ids} />
        <List title="แบบของฉัน" titles={list(true)} ids={ids} />
        {titles && list(true).length === 0 && (
          <p className="text-xs text-muted">จัดรูปแบบข้อความแล้วกด “บันทึกเป็นแบบข้อความ” ในแผงทางขวา แบบจะอยู่ที่นี่และใช้ได้ทุกโปรเจกต์</p>
        )}
      </div>
    </section>
  );
}

function List({ title, titles, ids }: { title: string; titles: Title[]; ids: string[] }) {
  return (
    <section aria-label={title} className="mb-4">
      <h3 className="mb-1.5 text-xs text-muted">{title}</h3>
      <ul className="grid grid-cols-[repeat(auto-fill,minmax(8rem,1fr))] gap-2">
        {titles.map((t) => <Card key={t.id ?? t.name} title={t} ids={ids} />)}
      </ul>
    </section>
  );
}

function Card({ title, ids }: { title: Title; ids: string[] }) {
  const { name, text, id } = title;
  return (
    <li aria-label={`แบบ ${name}`} className="min-w-0 overflow-hidden rounded-md border border-line hover:border-muted">
      <button type="button" aria-label={`วางข้อความแบบ ${name}`} title="วางที่ Playhead" className="block w-full text-left" onClick={() => void texts.add(title)}>
        <span className="grid h-16 place-items-center overflow-hidden bg-[#4a5058] px-2" aria-hidden>
          <span style={sample(text)}>{text.content}</span>
        </span>
        <span className="block truncate px-2 pt-1.5">{name}</span>
      </button>
      <div className="flex gap-1 px-1 pb-1">
        <KeyButton label={`ใช้รูปแบบ ${name} กับข้อความที่เลือก`} disabled={ids.length === 0} onClick={() => void texts.apply(title, ids)}>
          <Replace size={14} aria-hidden />
        </KeyButton>
        {id && <KeyButton label={`เปลี่ยนชื่อแบบ ${name}`} disabled={false} onClick={() => texts.askRename(title)}><Pencil size={14} aria-hidden /></KeyButton>}
        {id && <KeyButton label={`ลบแบบ ${name}`} disabled={false} onClick={() => texts.askDelete(title)}><Trash2 size={14} aria-hidden /></KeyButton>}
      </div>
    </li>
  );
}

const alpha = (color: string, percent: number) => `color-mix(in srgb, ${color} ${percent}%, transparent)`;

/** ตัวอย่างย่อด้วย CSS สัดส่วนต่อขนาดตัวอักษรตรงกับของจริง แต่ตัวเล็กถูกขยายให้อ่านออก */
function sample(t: Text): CSSProperties {
  const em = (value: number) => `${(value / t.size).toFixed(3)}em`;
  const angle = (t.shadowAngle * Math.PI) / 180;
  const lines = t.content.split("\n").length;
  return {
    fontFamily: `"${t.font}", "Leelawadee UI"`,
    fontSize: lines > 3 ? 8 : lines > 1 ? 11 : t.size > 120 ? 20 : 14,
    fontWeight: t.bold ? 700 : 400,
    fontStyle: t.italic ? "italic" : "normal",
    color: t.color,
    textAlign: t.align,
    lineHeight: 1.35 * (t.lineSpacing / 100),
    whiteSpace: "pre",
    ...(t.outlineWidth > 0 ? { WebkitTextStroke: `${em(t.outlineWidth * 2)} ${t.outlineColor}`, paintOrder: "stroke fill" } : {}),
    ...(t.shadowOpacity > 0 ? {
      textShadow: `${em(t.shadowDistance * Math.sin(angle))} ${em(-t.shadowDistance * Math.cos(angle))} ${em(t.shadowSoftness)} ${alpha(t.shadowColor, t.shadowOpacity)}`,
    } : {}),
    ...(t.backgroundOpacity > 0 ? {
      background: alpha(t.backgroundColor, t.backgroundOpacity), padding: `${em(t.backgroundPadding / 2)} ${em(t.backgroundPadding)}`,
      borderRadius: em(t.backgroundRadius),
    } : {}),
  };
}
