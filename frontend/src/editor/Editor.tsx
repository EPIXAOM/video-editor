import { type ReactNode, useState } from "react";
import { Group, Panel, Separator } from "react-resizable-panels";
import { CommandButton } from "../components/Button";
import { type CommandId, commands } from "../commands";
import { browserMedia, useApp, type Workspace } from "../stores/app";
import { FilterPanel } from "../audio/FilterPanel";
import { Mixer } from "../audio/Mixer";
import { ColorPanel } from "../color/ColorPanel";
import { KeyframePanel } from "../motion/KeyframePanel";
import { Monitor } from "../preview/Monitor";
import { Timeline } from "../timeline/Timeline";
import { EffectBrowser } from "./EffectBrowser";
import { Inspector } from "./Inspector";
import { MediaBrowser } from "./MediaBrowser";
import { PresetDialogs } from "./PresetDialogs";
import { SubtitlePanel } from "./SubtitlePanel";
import { TitleBrowser } from "./TitleBrowser";

const BAR = "bg-line hover:bg-muted focus-visible:bg-accent";

export function Editor() {
  const workspace = useApp((s) => s.workspace);
  return (
    <>
      <Toolbar />
      {workspace === "cut" ? <CutLayout /> : workspace === "color" ? <ColorLayout /> : workspace === "audio" ? <AudioLayout /> : workspace === "effects" ? <EffectsLayout /> : <EditLayout />}
      <PresetDialogs />
      <StatusBar />
    </>
  );
}

function EditLayout() {
  return <Panels left={<Library />} bottom={<Timeline />} height="66%" />;
}

const BOTTOMS = [["keyframes", "Keyframe"], ["timeline", "Timeline"]] as const;

/** หน้าทำ Effect: รายการ Effect จอภาพ ค่าของคลิป และ Keyframe ทุกตัวของคลิปนั้นด้านล่าง */
function EffectsLayout() {
  const [shown, setShown] = useState<(typeof BOTTOMS)[number][0]>("keyframes");
  const project = useApp((s) => s.view?.project);
  const bottom = (
    <div className="flex h-full flex-col">
      <div role="tablist" aria-label="แผงด้านล่าง" className="flex border-b border-line bg-panel text-sm">
        {BOTTOMS.map(([id, label]) => (
          <button
            key={id} type="button" role="tab" aria-selected={shown === id}
            className={`h-8 px-5 ${shown === id ? "bg-raised text-ink" : "text-muted hover:text-ink"}`}
            onClick={() => setShown(id)}
          >
            {label}
          </button>
        ))}
      </div>
      <div className="min-h-0 flex-1">{shown === "timeline" ? <Timeline /> : project && <KeyframePanel project={project} />}</div>
    </div>
  );
  return <Panels left={<EffectBrowser />} bottom={bottom} height="54%" />;
}

function Panels({ left, bottom, height }: { left: ReactNode; bottom: ReactNode; height: string }) {
  return (
    <Group orientation="vertical" className="min-h-0 flex-1">
      <Panel defaultSize={height} minSize={220}>
        <Group orientation="horizontal">
          <Panel defaultSize="26%" minSize={260}>
            {left}
          </Panel>
          <Separator aria-label="ปรับความกว้างของรายการไฟล์" className={`w-1 ${BAR}`} />
          <Panel minSize={320} className="@container">
            <Monitor />
          </Panel>
          <Separator aria-label="ปรับความกว้างของแผงรายละเอียด" className={`w-1 ${BAR}`} />
          <Panel defaultSize="24%" minSize={220} maxSize="40%">
            <Inspector />
          </Panel>
        </Group>
      </Panel>
      <Separator aria-label="ปรับความสูงของ Timeline" className={`h-1 ${BAR}`} />
      <Panel minSize={190}>
        {bottom}
      </Panel>
    </Group>
  );
}

const LIBRARIES = [["media", "ไฟล์"], ["titles", "ข้อความ"], ["subtitles", "คำบรรยาย"], ["effects", "Effect"]] as const;

/** รายการทางซ้ายของหน้าตัดต่อ */
function Library() {
  const shown = useApp((s) => s.library);
  return (
    <div className="flex h-full flex-col">
      <div role="tablist" aria-label="รายการทางซ้าย" className="flex border-b border-line bg-panel text-sm">
        {LIBRARIES.map(([id, label]) => (
          <button
            key={id} type="button" role="tab" aria-selected={shown === id}
            className={`h-8 flex-1 ${shown === id ? "bg-raised text-ink" : "text-muted hover:text-ink"}`}
            onClick={() => useApp.setState({ library: id })}
          >
            {label}
          </button>
        ))}
      </div>
      <div className="min-h-0 flex-1">{shown === "titles" ? <TitleBrowser /> : shown === "subtitles" ? <SubtitlePanel /> : shown === "effects" ? <EffectBrowser /> : <MediaBrowser />}</div>
    </div>
  );
}

/** หน้า Color: จอใหญ่คู่กับเครื่องมือสี และ Timeline ไว้เลือกคลิป */
function ColorLayout() {
  return (
    <Group orientation="vertical" className="min-h-0 flex-1">
      <Panel defaultSize="72%" minSize={260}>
        <Group orientation="horizontal">
          <Panel minSize={320} className="@container">
            <Monitor />
          </Panel>
          <Separator aria-label="ปรับความกว้างของเครื่องมือสี" className={`w-1 ${BAR}`} />
          <Panel defaultSize="34%" minSize={320} maxSize="55%">
            <ColorPanel />
          </Panel>
        </Group>
      </Panel>
      <Separator aria-label="ปรับความสูงของ Timeline" className={`h-1 ${BAR}`} />
      <Panel minSize={150}>
        <Timeline />
      </Panel>
    </Group>
  );
}

/** หน้า Audio: จอเล็ก Mixer และ Filter ของช่องที่เลือก */
function AudioLayout() {
  return (
    <Group orientation="vertical" className="min-h-0 flex-1">
      <Panel defaultSize="66%" minSize={300}>
        <Group orientation="horizontal">
          <Panel defaultSize="30%" minSize={260} className="@container">
            <Monitor />
          </Panel>
          <Separator aria-label="ปรับความกว้างของจอภาพ" className={`w-1 ${BAR}`} />
          <Panel minSize={240}>
            <Mixer />
          </Panel>
          <Separator aria-label="ปรับความกว้างของแผง Filter" className={`w-1 ${BAR}`} />
          <Panel defaultSize="32%" minSize={300} maxSize="50%">
            <FilterPanel />
          </Panel>
        </Group>
      </Panel>
      <Separator aria-label="ปรับความสูงของ Timeline" className={`h-1 ${BAR}`} />
      <Panel minSize={150}>
        <Timeline />
      </Panel>
    </Group>
  );
}

/** คำสั่งที่ใช้บ่อยเมื่อเลือกไฟล์ทางซ้ายแล้ววางลง Timeline ทีละช็อต */
const CUT_TOOLS: [CommandId, string][] = [
  ["append", "ต่อท้าย"], ["insertMedia", "แทรก"], ["overwriteMedia", "วางทับ"], ["split", "ตัด"],
  ["rippleTrimStart", "ตัดหัว"], ["rippleTrimEnd", "ตัดท้าย"], ["rippleDelete", "ลบและปิดช่อง"], ["freezeInsert", "ภาพนิ่ง"],
];

/** หน้า Cut: จอใหญ่ ไม่มีแผงรายละเอียด และเห็นทั้ง Timeline สำหรับประกอบเรื่องอย่างเร็ว */
function CutLayout() {
  return (
    <Group orientation="vertical" className="min-h-0 flex-1">
      <Panel defaultSize="62%" minSize={220}>
        <Group orientation="horizontal">
          <Panel defaultSize="26%" minSize={240}>
            <MediaBrowser />
          </Panel>
          <Separator aria-label="ปรับความกว้างของรายการไฟล์" className={`w-1 ${BAR}`} />
          <Panel minSize={320} className="@container">
            <Monitor />
          </Panel>
        </Group>
      </Panel>
      <Separator aria-label="ปรับความสูงของ Timeline" className={`h-1 ${BAR}`} />
      <Panel minSize={220} className="flex flex-col">
        <div role="toolbar" aria-label="เครื่องมือ Cut" className="flex flex-wrap gap-1 border-b border-line bg-panel px-2 py-1">
          {CUT_TOOLS.map(([id, text]) => <CommandButton key={id} id={id} text={text} showLabel />)}
        </div>
        <div className="min-h-0 flex-1"><Timeline /></div>
      </Panel>
    </Group>
  );
}

const WORKSPACES: { id: Workspace; label: string; title: string; command: CommandId }[] = [
  { id: "edit", label: "ตัดต่อ", title: "ตัดต่อ (Ctrl+1)", command: "editWorkspace" },
  { id: "cut", label: "Cut", title: "Cut: ประกอบเรื่องอย่างเร็ว (Ctrl+2)", command: "cutWorkspace" },
  { id: "effects", label: "Effects", title: "Effects: ทำ Effect และการเคลื่อนไหวด้วย Keyframe (Ctrl+3)", command: "effectsWorkspace" },
  { id: "color", label: "Color", title: "Color: ปรับสี (Ctrl+4)", command: "colorWorkspace" },
  { id: "audio", label: "Audio", title: "Audio: Mixer และ Filter เสียง (Ctrl+5)", command: "audioWorkspace" },
];

function WorkspaceBar() {
  const current = useApp((s) => s.workspace);
  return (
    <div role="tablist" aria-label="Workspace" className="flex h-full">
      {WORKSPACES.map((w) => (
        <button
          key={w.id} type="button" role="tab" aria-selected={current === w.id}
          title={w.title}
          className={`h-full px-3 ${current === w.id ? "bg-raised text-ink" : "hover:text-ink"}`}
          onClick={commands[w.command].run}
        >
          {w.label}
        </button>
      ))}
    </div>
  );
}

function Toolbar() {
  const name = useApp((s) => s.view?.name);
  const path = useApp((s) => s.view?.path);
  const dirty = useApp((s) => s.view?.dirty);
  return (
    <header className="grid grid-cols-[1fr_auto_1fr] items-center border-b border-line bg-panel px-2 py-1.5">
      <div role="toolbar" aria-label="โปรเจกต์" className="flex gap-1">
        <CommandButton id="home" />
        <CommandButton id="open" />
        <CommandButton id="save" />
        <CommandButton id="saveAs" />
        <span className="mx-1 w-px self-stretch bg-line" />
        <CommandButton id="undo" />
        <CommandButton id="redo" />
        <span className="mx-1 w-px self-stretch bg-line" />
        <CommandButton id="settings" />
        <CommandButton id="versions" />
      </div>
      <h1 className="max-w-[40vw] truncate text-sm" title={path ?? "ยังไม่เคยบันทึกเป็นไฟล์"}>
        {name}
        {dirty && <span className="text-muted"> (ยังไม่บันทึก)</span>}
      </h1>
      <div className="flex justify-end gap-2">
        <CommandButton id="preferences" />
        <CommandButton id="export" showLabel variant="primary" />
      </div>
    </header>
  );
}

function StatusBar() {
  const notice = useApp((s) => s.notice);
  const count = useApp((s) => browserMedia(s).length);
  const selected = useApp((s) => s.selection.size);
  const folders = useApp((s) => s.folders.size);
  const chosen = [folders > 0 && `${folders} โฟลเดอร์`, selected > 0 && `${selected} จาก ${count} ไฟล์`].filter(Boolean).join(" · ");
  return (
    <footer className="flex h-8 items-center justify-between gap-3 border-t border-line bg-panel pr-3 text-xs text-muted">
      <WorkspaceBar />
      <span role="status" className="min-w-0 flex-1 truncate">{notice}</span>
      <span>{chosen ? `เลือก ${chosen}` : `${count} ไฟล์`}</span>
    </footer>
  );
}
