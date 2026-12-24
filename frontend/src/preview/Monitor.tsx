import { useEffect, useRef, useState } from "react";
import { CommandButton } from "../components/Button";
import { ContextMenu, type MenuRequest } from "../components/ContextMenu";
import { QualitySelect } from "../editor/PreferencesDialog";
import { useApp } from "../stores/app";
import { PLAY_SPEEDS, player, showPicturesWith, timelineEnd, usePlayer } from "../stores/player";
import { formatTimecode } from "../timeline/geometry";
import type { Picture } from "./frame";
import { CompareOverlay } from "../color/CompareOverlay";
import { TransformOverlay } from "./TransformOverlay";
import { YuvRenderer } from "./YuvRenderer";

const ZOOMS = [0.25, 0.5, 1, 2];

export function Monitor() {
  const settings = useApp((s) => s.view?.project.settings);
  const fullscreen = useApp((s) => s.fullscreen);
  const [zoom, setZoom] = useState<number | null>(null);
  const [menu, setMenu] = useState<MenuRequest | null>(null);
  if (!settings) return null;
  const size = zoom === null || fullscreen
    ? { className: "h-full w-full" }
    : {
        className: "m-auto max-w-none shrink-0",
        style: { width: (settings.width * zoom) / devicePixelRatio, aspectRatio: `${settings.width} / ${settings.height}` },
      };
  return (
    <section
      aria-label="จอภาพ"
      className={fullscreen ? "fixed inset-0 z-30 flex flex-col bg-black" : "flex h-full flex-col bg-black"}
    >
      <div
        className="flex min-h-0 flex-1 overflow-auto"
        onContextMenu={(e) => {
          e.preventDefault();
          setMenu({ x: e.clientX, y: e.clientY, items: ["freezeInsert", "freezeToMedia", "exportFrame"] });
        }}
      >
        <Screen {...size} />
      </div>
      {menu && <ContextMenu request={menu} onClose={() => setMenu(null)} />}
      <div className="relative flex items-center justify-center gap-1 border-t border-line bg-panel p-1">
        <Position />
        <CommandButton id="toStart" />
        <CommandButton id="stepBack" />
        <PlayButton />
        <CommandButton id="stepForward" />
        <CommandButton id="toEnd" />
        <div className="absolute right-1 flex gap-1">
          <SpeedSelect />
          <QualitySelect className="h-9 rounded-md bg-panel px-1 text-sm @max-xl:hidden" />
          {!fullscreen && (
            <select
              value={zoom ?? "fit"} aria-label="ขนาดที่แสดง" title="ขนาดที่แสดง"
              onChange={(e) => setZoom(e.target.value === "fit" ? null : Number(e.target.value))}
              className="h-9 rounded-md bg-panel px-1 text-sm @max-lg:hidden"
            >
              <option value="fit">พอดี</option>
              {ZOOMS.map((z) => <option key={z} value={z}>{`${z * 100}%`}</option>)}
            </select>
          )}
          {!fullscreen && <CommandButton id="freezeInsert" />}
          <CommandButton id="fullscreen" />
        </div>
      </div>
    </section>
  );
}

function SpeedSelect() {
  const speed = usePlayer((s) => s.speed);
  return (
    <select
      value={speed} aria-label="ความเร็วการเล่น" title={speed === 100 ? "ความเร็วการเล่น (J ช้าลง, L เร็วขึ้น)" : "ความเร็วการเล่น ไม่มีเสียงเมื่อไม่ใช่ 100%"}
      onChange={(e) => player.setSpeed(Number(e.target.value))}
      className={`h-9 rounded-md bg-panel px-1 text-sm @max-md:hidden ${speed === 100 ? "" : "text-accent"}`}
    >
      {PLAY_SPEEDS.map((s) => <option key={s} value={s}>{`${s}%`}</option>)}
    </select>
  );
}

function PlayButton() {
  const playing = usePlayer((s) => s.playing);
  return <CommandButton id={playing ? "pause" : "play"} />;
}

function Position() {
  const frame = usePlayer((s) => s.frame);
  const rate = useApp((s) => s.view?.project.settings.frameRate);
  const end = useApp(timelineEnd);
  if (!rate) return null;
  return (
    <p className="absolute left-3 text-sm tabular-nums">
      <span data-testid="timecode">{formatTimecode(frame, rate)}</span>
      <span className="text-muted @max-xl:hidden"> / {formatTimecode(end, rate)}</span>
    </p>
  );
}

function Screen(props: { className: string; style?: { width: number; aspectRatio: string } }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  // หน้า Color ไม่มีกรอบย้ายภาพ จะได้ไม่บังสีและไม่ชนกับเส้นเทียบ
  const coloring = useApp((s) => s.workspace === "color");
  useEffect(() => {
    const element = canvas.current;
    if (!element) return;
    let renderer: YuvRenderer | null = null;
    let last: Picture | null = null;
    const draw = (picture: Picture) => {
      last = picture;
      const { width, height } = picture;
      if (renderer?.width !== width || renderer.height !== height) {
        renderer = new YuvRenderer(element, width, height);
      }
      renderer.draw(picture.yuv);
      element.dataset.frame = String(picture.frame);
    };
    // การ์ดจอรีเซ็ตได้ เช่น หลังเครื่องตื่นจาก sleep
    const lost = (e: Event) => e.preventDefault();
    const restored = () => {
      renderer = null;
      if (last) draw(last);
    };
    element.addEventListener("webglcontextlost", lost);
    element.addEventListener("webglcontextrestored", restored);
    const stop = showPicturesWith(draw);
    return () => {
      stop();
      element.removeEventListener("webglcontextlost", lost);
      element.removeEventListener("webglcontextrestored", restored);
    };
  }, []);
  return (
    <div className={`relative ${props.className}`} style={props.style}>
      <canvas ref={canvas} className="absolute inset-0 h-full w-full object-contain" />
      {coloring ? <CompareOverlay /> : <TransformOverlay />}
    </div>
  );
}
