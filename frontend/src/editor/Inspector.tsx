import { type ReactNode, useState } from "react";
import { CommandButton } from "../components/Button";
import { Fold } from "../components/Fold";
import type { Clip } from "../generated/Clip";
import type { MediaRef } from "../generated/MediaRef";
import type { Project } from "../generated/Project";
import type { Settings } from "../generated/Settings";
import { fileName, formatDuration, formatFrameRate, formatSize } from "../services/format";
import { actions, browserMedia, type ClipTab, useApp } from "../stores/app";
import { usePreferences } from "../stores/preferences";
import { allClips, clipName, formatTimecode } from "../timeline/geometry";
import { soundName, soundsOf } from "../timeline/sounds";
import { Picture } from "./MediaBrowser";
import { ClipSoundPanel } from "../audio/ClipSoundPanel";
import { EffectsPanel } from "./EffectsPanel";
import { TextPanel } from "./TextPanel";
import { TransformPanel } from "./TransformPanel";
import { TransitionPanel } from "./TransitionPanel";

export function Inspector() {
  const project = useApp((s) => s.view?.project);
  const media = useApp(browserMedia);
  const selection = useApp((s) => s.selection);
  const clips = useApp((s) => s.clips);
  if (!project) return null;
  const chosen = media.filter((m) => selection.has(m.id));
  const [first] = chosen;
  return (
    <aside aria-label="รายละเอียด" className="h-full overflow-auto bg-panel p-4 text-sm">
      {clips.size > 0 ? (
        <ClipDetails project={project} ids={clips} />
      ) : first && chosen.length === 1 ? (
        <MediaDetails key={first.id} media={first} />
      ) : first ? (
        <ManyDetails media={chosen} />
      ) : (
        <ProjectDetails settings={project.settings} />
      )}
    </aside>
  );
}

function MediaDetails({ media }: { media: MediaRef }) {
  const missing = useApp((s) => s.missing.has(media.id));
  const proxy = usePreferences((s) => s.proxies.ready.includes(media.fingerprint));
  const { video, audio, duration, kind } = media.info;
  return (
    <>
      {video && <Picture media={media} className="aspect-video w-full" />}
      <h2 className="mt-3 font-semibold break-all">{fileName(media.path)}</h2>
      {missing && (
        <div className="mt-2 grid gap-2">
          <p className="text-bad">ไม่พบไฟล์ที่ตำแหน่งเดิม ชี้ไฟล์นี้ให้โปรแกรม แล้วไฟล์อื่นที่ย้ายไปด้วยกันจะถูกจับคู่ให้</p>
          <CommandButton id="relink" showLabel variant="normal" />
        </div>
      )}
      <Facts>
        {duration !== null && <Fact label="ความยาว">{formatDuration(duration)}</Fact>}
        {video && <Fact label="ขนาดภาพ">{`${video.width}×${video.height}`}</Fact>}
        {kind === "video" && video?.frameRate && (
          <Fact label="เฟรมต่อวินาที">{formatFrameRate(video.frameRate)}</Fact>
        )}
        <Fact label="ขนาดไฟล์">{formatSize(media.sizeBytes)}</Fact>
      </Facts>
      <Fold id="media" title="ข้อมูลเพิ่มเติม">
        <Facts>
          {video && <Fact label="รูปแบบภาพ">{video.codec}</Fact>}
          {audio && <Fact label="รูปแบบเสียง">{audio.codec}</Fact>}
          {soundsOf(media).map((a, i, all) => (
            <Fact key={i} label={all.length > 1 ? soundName(media, i) : "เสียง"}>{`${a.sampleRate / 1000} kHz · ${a.channels} ช่อง`}</Fact>
          ))}
          {!audio && kind === "video" && <Fact label="เสียง">ไม่มี</Fact>}
          {proxy && <Fact label="Proxy">มีแล้ว</Fact>}
        </Facts>
        <p className="mt-3 text-muted">ตำแหน่งไฟล์</p>
        <p className="break-all select-text">{media.path}</p>
      </Fold>
    </>
  );
}

function ManyDetails({ media }: { media: MediaRef[] }) {
  const sum = (pick: (m: MediaRef) => number) => media.reduce((total, m) => total + pick(m), 0);
  return (
    <>
      <h2 className="font-semibold">เลือก {media.length} ไฟล์</h2>
      <Facts>
        <Fact label="ความยาวรวม">{formatDuration(sum((m) => m.info.duration ?? 0))}</Fact>
        <Fact label="ขนาดรวม">{formatSize(sum((m) => m.sizeBytes))}</Fact>
      </Facts>
    </>
  );
}

function ProjectDetails({ settings }: { settings: Settings }) {
  return (
    <>
      <h2 className="font-semibold">ค่าของโปรเจกต์</h2>
      <Facts>
        <Fact label="ขนาดภาพ">{`${settings.width}×${settings.height}`}</Fact>
        <Fact label="เฟรมต่อวินาที">{formatFrameRate(settings.frameRate)}</Fact>
        <Fact label="เสียง">{`${settings.sampleRate / 1000} kHz`}</Fact>
      </Facts>
      <div className="mt-3 grid"><CommandButton id="settings" showLabel variant="normal" /></div>
      <p className="mt-4 text-muted">เลือกไฟล์หรือคลิปเพื่อดูรายละเอียด</p>
    </>
  );
}

function ClipDetails({ project, ids }: { project: Project; ids: ReadonlySet<string> }) {
  const clips = allClips(project).filter((c) => ids.has(c.id));
  // ภาพและเสียงที่ลิงก์กันนับเป็นคลิปเดียว
  const separate = new Map(clips.map((c) => [c.link ?? c.id, c]));
  const [clip] = clips;
  if (!clip) return null;
  const rate = project.settings.frameRate;
  // ค่าภาพใช้กับคลิปบน track ภาพเท่านั้น
  const visual = project.tracks
    .filter((t) => t.kind === "visual")
    .flatMap((t) => t.clips)
    .filter((c) => ids.has(c.id));
  const sounds = allClips(project, "audio").filter((c) => ids.has(c.id));
  if (separate.size > 1) {
    const total = [...separate.values()].reduce((sum, c) => sum + c.duration, 0);
    return (
      <>
        <h2 className="font-semibold">เลือก {separate.size} คลิป</h2>
        <Facts><Fact label="ความยาวรวม">{formatTimecode(total, rate)}</Fact></Facts>
        <ClipPanels
          project={project} visual={visual} sounds={sounds}
          speed={clips.some((c) => !c.text) && <SpeedField key={[...separate.values()].map((c) => c.id + c.speed).join()} clips={[...separate.values()]} />}
        />
      </>
    );
  }
  const media = project.media.find((m) => m.id === clip.mediaId);
  const still = clip.text !== undefined || media?.info.kind === "image";
  return (
    <>
      <h2 className="font-semibold break-all">{clipName(project, clip)}</h2>
      <ClipPanels
        project={project} visual={visual} sounds={sounds}
        speed={!still && <SpeedField key={clip.id + clip.speed} clips={[...separate.values()]} />}
      />
      <Fold id="clip" title="เวลาของคลิป">
        <Facts>
          <Fact label="เริ่มที่">{formatTimecode(clip.start, rate)}</Fact>
          <Fact label="จบที่">{formatTimecode(clip.start + clip.duration, rate)}</Fact>
          <Fact label="ความยาว">{formatTimecode(clip.duration, rate)}</Fact>
          {!still && (
            <Fact label="เริ่มจากต้นฉบับที่">{formatDuration(clip.sourceIn, 2)}</Fact>
          )}
        </Facts>
      </Fold>
    </>
  );
}

const TAB_LABEL: Record<ClipTab, string> = { text: "ข้อความ", visual: "ภาพ", effects: "เอฟเฟกต์", sound: "เสียง" };

/** ค่าของคลิปแบ่งเป็นแท็บ แสดงเฉพาะแท็บที่คลิปที่เลือกมี */
function ClipPanels({ project, visual, sounds, speed }: { project: Project; visual: Clip[]; sounds: Clip[]; speed: ReactNode }) {
  const written = visual.filter((c) => c.text);
  const memory = written.length > 0 ? "textTab" : "clipTab";
  const chosen = useApp((s) => s[memory]);
  const tabs: ClipTab[] = [
    ...(written.length > 0 ? ["text" as const] : []),
    ...(visual.length > 0 ? ["visual" as const, "effects" as const] : []),
    ...(sounds.length > 0 ? ["sound" as const] : []),
  ];
  const tab = tabs.includes(chosen) ? chosen : tabs[0];
  const used = visual.some((c) => (c.effects?.length ?? 0) > 0);
  const choose = (id: ClipTab | undefined) => id && useApp.setState({ [memory]: id });
  return (
    <>
      {tabs.length > 1 && (
        <div
          role="tablist" aria-label="ค่าของคลิป" className="mt-3 flex gap-1 rounded-md bg-base-bg p-1"
          onKeyDown={(e) => {
            const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
            if (!step || !tab) return;
            e.preventDefault();
            e.stopPropagation();
            const next = (tabs.indexOf(tab) + step + tabs.length) % tabs.length;
            choose(tabs[next]);
            (e.currentTarget.children[next] as HTMLElement).focus();
          }}
        >
          {tabs.map((id) => (
            <button
              key={id} type="button" role="tab" aria-selected={tab === id} tabIndex={tab === id ? 0 : -1}
              title={id === "effects" && used ? "คลิปนี้มี Effect" : undefined}
              className={`flex h-7 min-w-0 flex-1 items-center justify-center gap-1 rounded text-xs ${tab === id ? "bg-raised text-ink" : "text-muted hover:text-ink"}`}
              onClick={() => choose(id)}
            >
              <span className="truncate">{TAB_LABEL[id]}</span>
              {id === "effects" && used && <span aria-hidden className="size-1.5 shrink-0 rounded-full bg-accent" />}
            </button>
          ))}
        </div>
      )}
      <div className="[&>section:first-child]:mt-3 [&>section:first-child]:border-t-0 [&>section:first-child]:pt-0">
        {tab === "text" && <TextPanel clips={written} rate={project.settings.frameRate} />}
        {tab === "visual" && <><TransformPanel clips={visual} />{speed}</>}
        {tab === "effects" && <><EffectsPanel clips={visual} /><TransitionPanel clips={visual} project={project} /></>}
        {tab === "sound" && <><ClipSoundPanel clips={sounds} project={project} />{visual.length === 0 && speed}</>}
      </div>
    </>
  );
}

const SPEEDS = [50, 100, 150, 200];

/** พิมพ์ร้อยละแล้วกด Enter หรือเลือกค่าที่ใช้บ่อย ความยาวคลิปเปลี่ยนตามและคลิปที่อยู่หลังเลื่อนตาม */
export function SpeedField({ clips }: { clips: Clip[] }) {
  const [text, setText] = useState(String(clips[0]?.speed ?? 100));
  const apply = (value: number) => {
    if (!Number.isFinite(value) || value === clips[0]?.speed) return;
    void actions.editTimeline({ type: "setSpeed", clips: clips.map((c) => c.id), speed: Math.round(value) });
  };
  return (
    <div className="mt-3 grid gap-2">
      <label className="flex items-center justify-between gap-2">
        <span className="text-muted">ความเร็ว (%)</span>
        <input
          type="number" min={10} max={1000} step={5} value={text} aria-label="ความเร็วคลิป (%)"
          className="h-8 w-24 rounded-md bg-raised px-2 text-right tabular-nums"
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            e.stopPropagation();
            if (e.key === "Enter") apply(Number(text));
          }}
          onBlur={() => apply(Number(text))}
        />
      </label>
      <div role="group" aria-label="ความเร็วที่ใช้บ่อย" className="flex flex-wrap gap-1">
        {SPEEDS.map((s) => (
          <button
            key={s} type="button" aria-pressed={clips[0]?.speed === s}
            className={`h-7 rounded px-2 text-xs ${clips[0]?.speed === s ? "bg-accent text-black" : "bg-raised"}`}
            onClick={() => apply(s)}
          >
            {s}%
          </button>
        ))}
      </div>
    </div>
  );
}

function Facts({ children }: { children: ReactNode }) {
  return <dl className="mt-3">{children}</dl>;
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex justify-between gap-4 border-t border-line py-2">
      <dt className="text-muted">{label}</dt>
      <dd className="text-right tabular-nums">{children}</dd>
    </div>
  );
}
