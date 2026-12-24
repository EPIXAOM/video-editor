import { api } from "../services/api";
import { fileName } from "../services/format";
import { actions, attempt, useApp } from "./app";

// app.ts ใช้ไฟล์นี้ด้วย จึงอ่าน useApp เมื่อถูกเรียก ไม่ใช่ตอนโหลด
const set = (part: Partial<ReturnType<typeof useApp.getState>>) => useApp.setState(part);
const get = () => useApp.getState();

/** รุ่นของรายการไฟล์ที่แสดงอยู่ ใช้เลี่ยงการอ่านซ้ำเมื่อไม่มีอะไรเปลี่ยน */
let shown = "";
let running: Promise<void> | null = null;
let again = false;

async function read() {
  const bins = await api.libraryBins();
  const { source } = get();
  const bin = bins.find((b) => b.id === source);
  if (!bin) {
    set(source === null ? { bins } : { bins, source: null, binFiles: [], selection: new Set(), anchor: null });
    shown = "";
    return;
  }
  const version = `${bin.id}:${bin.version}`;
  if (version === shown) {
    set({ bins });
    return;
  }
  const binFiles = await api.binFiles(bin.id);
  // ผู้ใช้อาจเปลี่ยนไปดูโฟลเดอร์อื่นระหว่างรอ
  if (get().source !== bin.id) return;
  shown = version;
  const ids = new Set(binFiles.map((m) => m.id));
  set({ bins, binFiles, selection: new Set([...get().selection].filter((id) => ids.has(id))) });
}

/** ระหว่างอ่านโฟลเดอร์ใหญ่มีเหตุการณ์มาถี่ จึงอ่านทีละครั้งและไม่ตกครั้งสุดท้าย */
function refresh(): Promise<void> {
  if (running) {
    again = true;
    return running;
  }
  running = (async () => {
    do {
      again = false;
      await read();
    } while (again);
  })().finally(() => {
    running = null;
  });
  return running;
}

export const library = {
  attach: async () => {
    await api.libraryAttach(({ added, folder }) => {
      refresh().catch(actions.fail);
      if (!get().view) return;
      if (added > 0) set({ notice: `พบไฟล์ใหม่ ${added} ไฟล์ใน ${fileName(folder)}` });
      void actions.refreshMissing();
    });
    await refresh();
  },
  /** null คือไฟล์ในโปรเจกต์ */
  show: (source: string | null) => {
    if (source === get().source) return;
    shown = "";
    set({ source, binFiles: [], selection: new Set(), anchor: null });
    if (source) refresh().catch(actions.fail);
  },
  add: () =>
    attempt(async () => {
      const id = await api.addBin();
      if (!id) return;
      await refresh();
      library.show(id);
    }),
  rescan: () =>
    attempt(async () => {
      const { source } = get();
      if (source) await api.rescanBin(source);
      set({ notice: "กำลังอ่านโฟลเดอร์ใหม่" });
    }),
  remove: () =>
    attempt(async () => {
      const { source } = get();
      if (!source) return;
      await api.removeBin(source);
      await refresh();
      set({ notice: "นำโฟลเดอร์ออกจาก Smart Bin แล้ว ไฟล์ในเครื่องยังอยู่ครบ" });
    }),
};
