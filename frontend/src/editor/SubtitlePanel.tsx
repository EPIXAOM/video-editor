import { ArrowLeftToLine, ArrowRightToLine, Trash2 } from "lucide-react";
import { useEffect, useMemo, useRef } from "react";
import { Button, CommandButton } from "../components/Button";
import { TimecodeField } from "../components/TimecodeField";
import type { Clip } from "../generated/Clip";
import type { FrameRate } from "../generated/FrameRate";
import { actions, useApp } from "../stores/app";
import { usePlayer } from "../stores/player";
import { chosenTrack, subtitles, subtitleTracks, useSubtitles } from "../stores/subtitles";
import { clipEnd } from "../timeline/geometry";
import { KeyButton } from "./ParamRow";
import { ContentField } from "./TextPanel";
import { useScrollBox, visibleRange } from "./window";

/** ความสูงหนึ่งบรรทัด ต้องตรงกับ h-[92px] ใน Row */
const ROW = { columns: 1, row: 92, gap: 0 };

/** รายการคำบรรยายที่แก้ข้อความและเวลาได้ตรงนี้ รูปแบบตัวอักษรแก้ในแผงทางขวา */
export function SubtitlePanel() {
  const project = useApp((s) => s.view?.project);
  const wanted = useSubtitles((s) => s.track);
  const chosen = useApp((s) => s.clips);
  if (!project) return null;
  const tracks = subtitleTracks(project);
  const track = chosenTrack(project, wanted);
  const cues = track?.clips.filter((c) => c.text) ?? [];
  const [style] = cues.filter((c) => chosen.has(c.id));
  return (
    <section aria-label="คำบรรยาย" className="flex h-full flex-col bg-panel text-sm">
      <div className="flex flex-wrap gap-1 border-b border-line p-2">
        <CommandButton id="addSubtitle" text="เพิ่ม" showLabel variant="normal" />
        <CommandButton id="importSubtitles" text="นำเข้า" showLabel variant="normal" />
        <Button disabled={cues.length === 0} title="ส่งออกเป็นไฟล์ .srt" onClick={() => track && void subtitles.export(track.id)}>ส่งออก SRT</Button>
      </div>
      {!track ? (
        <div className="p-3 text-xs leading-relaxed text-muted">
          <p>ยังไม่มีคำบรรยาย เลื่อน Playhead ไปจุดที่เริ่มพูดแล้วกด “เพิ่ม” หรือนำเข้าไฟล์ .srt หรือ .vtt ที่มีอยู่</p>
          <p className="mt-2">คำบรรยายจะฝังในภาพเมื่อส่งออกวิดีโอ ถ้าต้องการไฟล์แยก เช่นสำหรับ YouTube ให้ส่งออก SRT แล้วซ่อน track คำบรรยายก่อนส่งออกวิดีโอ</p>
        </div>
      ) : (
        <>
          <div className="flex items-center gap-2 border-b border-line px-3 py-2 text-xs">
            {tracks.length > 1 ? (
              <select aria-label="track คำบรรยาย" value={track.id} className="h-7 min-w-0 flex-1 rounded-md bg-raised px-2" onChange={(e) => subtitles.choose(e.target.value)}>
                {tracks.map((t) => <option key={t.id} value={t.id}>{t.name}</option>)}
              </select>
            ) : <span className="min-w-0 flex-1 truncate text-muted">{`${track.name} · ${cues.length} บรรทัด`}</span>}
            <button
              type="button" disabled={!style || track.locked} title="เลือกบรรทัดที่จัดรูปแบบแล้ว กดเพื่อให้ทุกบรรทัดใน track นี้เหมือนกัน"
              className="h-7 shrink-0 rounded-md bg-raised px-2 hover:text-accent disabled:opacity-40"
              onClick={() => style && void subtitles.shareStyle(style.id)}
            >
              ใช้รูปแบบนี้ทุกบรรทัด
            </button>
          </div>
          {track.locked && <p role="note" className="px-3 pt-2 text-xs text-accent">track นี้ล็อกอยู่ ปลดล็อกที่รูปกุญแจใน Timeline ก่อนแก้</p>}
          <Cues key={track.id} cues={cues} rate={project.settings.frameRate} locked={track.locked} selected={style?.id} />
        </>
      )}
    </section>
  );
}

function Cues({ cues, rate, locked, selected }: { cues: Clip[]; rate: FrameRate; locked: boolean; selected: string | undefined }) {
  const box = useRef<HTMLDivElement>(null);
  const view = useScrollBox(box, 0);
  const { from, to, before, after } = visibleRange(ROW, cues.length, view.top, view.height);
  // เฉพาะบรรทัดที่กำลังพูด จึงไม่วาดใหม่ทุกเฟรม
  const speaking = usePlayer((s) => cues.find((c) => c.start <= s.frame && s.frame < clipEnd(c))?.id);
  const place = useMemo(() => new Map(cues.map((c, i) => [c.id, i])), [cues]);
  const show = (id: string | undefined) => {
    const index = id === undefined ? undefined : place.get(id);
    const element = box.current;
    if (index === undefined || !element) return;
    const top = index * ROW.row;
    if (top < element.scrollTop || top + ROW.row > element.scrollTop + element.clientHeight) {
      element.scrollTop = Math.max(0, top - element.clientHeight / 3);
    }
  };
  useEffect(() => show(selected), [selected, view.height > 0]);
  useEffect(() => {
    if (usePlayer.getState().playing) show(speaking);
  }, [speaking]);
  return (
    <div ref={box} className="min-h-0 flex-1 overflow-auto">
      <ul style={{ paddingTop: before, paddingBottom: after }}>
        {cues.slice(from, to).map((c) => (
          <Row key={c.id} clip={c} rate={rate} locked={locked} selected={c.id === selected} speaking={c.id === speaking} />
        ))}
      </ul>
    </div>
  );
}

function Row({ clip, rate, locked, selected, speaking }: {
  clip: Clip; rate: FrameRate; locked: boolean; selected: boolean; speaking: boolean;
}) {
  const end = clipEnd(clip);
  const trim = (edge: "start" | "end", to: number) => void actions.editTimeline({ type: "trim", clip: clip.id, edge, to });
  const playhead = () => usePlayer.getState().frame;
  const icon = { size: 14, "aria-hidden": true };
  return (
    <li
      data-cue={clip.id} aria-current={speaking || undefined}
      className={`h-[92px] overflow-hidden border-b border-l-2 border-b-line px-2 pt-1.5 ${speaking ? "border-l-accent" : "border-l-transparent"} ${selected ? "bg-raised/50" : ""}`}
      onPointerDown={() => {
        if (!selected) subtitles.open(clip);
      }}
    >
      <fieldset disabled={locked} className="min-w-0">
        <div className="flex items-center gap-1 text-xs">
          <TimecodeField value={clip.start} rate={rate} label="เวลาเริ่ม" className="h-6 w-[5.6rem]" disabled={locked} onCommit={(f) => trim("start", f)} />
          <KeyButton label="เริ่มที่ Playhead" disabled={locked} onClick={() => trim("start", playhead())}><ArrowRightToLine {...icon} /></KeyButton>
          <TimecodeField value={end} rate={rate} label="เวลาจบ" className="h-6 w-[5.6rem]" disabled={locked} onCommit={(f) => trim("end", f)} />
          <KeyButton label="จบที่ Playhead" disabled={locked} onClick={() => trim("end", playhead())}><ArrowLeftToLine {...icon} /></KeyButton>
          <span className="flex-1" />
          <KeyButton label="ลบบรรทัดนี้" disabled={locked} onClick={() => void actions.editTimeline({ type: "delete", clips: [clip.id] })}><Trash2 {...icon} /></KeyButton>
        </div>
        <ContentField
          value={clip.text?.content ?? ""} label="คำบรรยาย" rows={2} className="mt-1 h-[3.1rem] resize-none px-2 py-1 leading-snug"
          change={(content) => ({ type: "setText", clips: [clip.id], patch: { content } })}
        />
      </fieldset>
    </li>
  );
}
