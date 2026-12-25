import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";
import { VoiceDialog } from "./audio/VoiceDialog";
import { handleShortcut } from "./commands";
import { ErrorBanner, ImportReportDialog, UnsavedDialog } from "./components/Messages";
import { DiagnosticsPage } from "./diagnostics/DiagnosticsPage";
import { Editor } from "./editor/Editor";
import { PreferencesDialog } from "./editor/PreferencesDialog";
import { ProjectDialogs } from "./editor/ProjectDialogs";
import { ExportDialog } from "./export/ExportDialog";
import type { DiagnosticsInfo } from "./generated/DiagnosticsInfo";
import { MarkerDialog } from "./timeline/Markers";
import { StartScreen } from "./start/StartScreen";
import { actions, useApp } from "./stores/app";
import { useExport } from "./stores/export";
import { useVoice, voiceBusy } from "./stores/voice";

export function App() {
  const ready = useApp((s) => s.ready);
  const open = useApp((s) => s.view !== null);
  const [diagnostics, setDiagnostics] = useState(false);

  useEffect(() => {
    void actions.init();
    // --bench เปิดหน้าตรวจเครื่องให้เอง
    void invoke<DiagnosticsInfo>("diagnostics_info").then((info) => info.autoRun && setDiagnostics(true));
  }, []);

  useEffect(() => {
    const blockMenu = (e: Event) => {
      if (!(e.target instanceof Element && e.target.closest("input"))) e.preventDefault();
    };
    const refresh = () => void actions.refreshMissing();
    addEventListener("keydown", handleShortcut);
    addEventListener("contextmenu", blockMenu);
    addEventListener("focus", refresh);
    const unlisten = getCurrentWindow().onCloseRequested((e) => {
      e.preventDefault();
      if (useExport.getState().step.name === "running") {
        useExport.setState({ notice: "กำลังส่งออกอยู่ กดยกเลิกการส่งออกก่อนจึงปิดโปรแกรมได้" });
      } else if (voiceBusy()) {
        useVoice.setState({
          error: { code: "VOICE_BUSY", message: "กำลังอัดเสียงอยู่", hint: "หยุดอัดก่อนจึงปิดโปรแกรมได้", detail: "" },
        });
      } else {
        void actions.quit();
      }
    });
    return () => {
      removeEventListener("keydown", handleShortcut);
      removeEventListener("contextmenu", blockMenu);
      removeEventListener("focus", refresh);
      void unlisten.then((stop) => stop());
    };
  }, []);

  if (diagnostics) return <DiagnosticsPage onBack={() => setDiagnostics(false)} />;
  return (
    <div className="flex h-screen flex-col select-none">
      <ErrorBanner />
      {!ready ? (
        <p role="status" className="m-auto text-sm text-muted">กำลังเปิดโปรแกรม</p>
      ) : open ? (
        <Editor />
      ) : (
        <StartScreen onDiagnostics={() => setDiagnostics(true)} />
      )}
      <DropTarget />
      <UnsavedDialog />
      <ImportReportDialog />
      <ExportDialog />
      <ProjectDialogs />
      <MarkerDialog />
      <VoiceDialog />
      <PreferencesDialog />
    </div>
  );
}

function DropTarget() {
  const open = useApp((s) => s.view !== null);
  const [over, setOver] = useState(false);
  useEffect(() => {
    const unlisten = getCurrentWebview().onDragDropEvent(({ payload }) => {
      setOver(payload.type === "enter" || payload.type === "over");
      if (payload.type === "drop" && useApp.getState().view) void actions.importPaths(payload.paths);
    });
    return () => void unlisten.then((stop) => stop());
  }, []);
  if (!over) return null;
  return (
    <div className="pointer-events-none fixed inset-2 z-40 grid place-items-center rounded-lg border-2 border-accent bg-black/70">
      <p className="text-lg font-semibold">{open ? "ปล่อยเพื่อนำเข้าไฟล์" : "สร้างหรือเปิดโปรเจกต์ก่อน แล้วลากไฟล์มาอีกครั้ง"}</p>
    </div>
  );
}
