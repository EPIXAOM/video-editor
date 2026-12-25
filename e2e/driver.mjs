// เปิดโปรแกรมจริง (debug build) แล้วควบคุมหน้าจอผ่าน DevTools ของ WebView2
import { execFileSync, spawn } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { chromium } from "playwright-core";

const root = resolve(import.meta.dirname, "..");
const PORT = 9333;
export const work = join(root, "target", "e2e ทดสอบ");
export const ffmpeg = join(root, "vendor/ffmpeg/bin/ffmpeg.exe");
const dialogFile = join(work, "dialog.txt");

export function resetWork() {
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  mkdirSync(work, { recursive: true });
}

/** คำตอบที่หน้าต่างเลือกไฟล์ครั้งถัดไปจะคืน */
export const answerDialog = (...paths) => writeFileSync(dialogFile, paths.join("\n"));

export async function launch({ realDialogs = false } = {}) {
  const child = spawn(join(root, "target/debug/video-editor.exe"), [], {
    env: {
      ...process.env,
      VE_DATA_DIR: join(work, "data"),
      ...(realDialogs ? {} : { VE_TEST_DIALOG: dialogFile }),
      WEBVIEW2_USER_DATA_FOLDER: join(work, "webview"),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`,
    },
    stdio: "ignore",
  });
  const exited = new Promise((done) => child.once("exit", done));
  let browser;
  for (let i = 0; !browser; i++) {
    try {
      browser = await chromium.connectOverCDP(`http://127.0.0.1:${PORT}`);
    } catch (e) {
      if (i > 60) throw e;
      await sleep(250);
    }
  }
  const page = browser.contexts()[0].pages()[0];
  page.setDefaultTimeout(10_000);
  try {
    await page.waitForFunction(() => document.querySelector("h1"));
  } catch (e) {
    // ถ้าไม่ปิด ตัวทดสอบจะรอโปรแกรมนี้ไม่จบ
    child.kill("SIGKILL");
    throw e;
  }
  return {
    page,
    pid: child.pid,
    exited,
    /** เหมือนโปรแกรมล่ม ไม่มีโอกาสเก็บงาน */
    crash: async () => {
      child.kill("SIGKILL");
      await exited;
      await sleep(500);
    },
    /** เหมือนกดปุ่ม X ของหน้าต่าง */
    clickClose: () =>
      execFileSync("powershell", ["-NoProfile", "-Command", `[void](Get-Process -Id ${child.pid}).CloseMainWindow()`]),
  };
}

/** ส่งเหตุการณ์เดียวกับที่ Tauri ส่งเมื่อผู้ใช้วางไฟล์จาก Explorer */
export const dropFiles = async (page, paths) => {
  // โปรแกรมรับไฟล์เมื่อหน้าตัดต่อเปิดแล้วเท่านั้น
  await page.locator("header button", { hasText: "ส่งออก" }).waitFor({ state: "attached" });
  await page.evaluate(
    (paths) =>
      window.__TAURI_INTERNALS__.invoke("plugin:event|emit_to", {
        target: { kind: "Webview", label: "main" },
        event: "tauri://drag-drop",
        payload: { paths, position: { x: 10, y: 10 } },
      }),
    paths,
  );
};

/** เลือกคำสั่งจากปุ่มที่เปิดเมนูในแถบไฟล์ `from` คือ "เพิ่ม" หรือ "มุมมอง" */
export async function fromMenu(page, from, item) {
  await page.getByRole("button", { name: from === "เพิ่ม" ? "เพิ่มไฟล์หรือโฟลเดอร์" : /^มุมมอง/ }).click();
  await page.locator("[role=menu]").getByRole(from === "เพิ่ม" ? "menuitem" : "menuitemcheckbox", { name: item }).click();
}

/** เปิดช่องค้นหาถ้ายังไม่เปิด */
export async function searchBox(page) {
  const box = page.getByLabel("ค้นหาชื่อไฟล์", { exact: true });
  if ((await box.count()) === 0) await page.getByRole("button", { name: "ค้นหา", exact: true }).click();
  return box;
}

/** แท็บของแผงรายละเอียด: ข้อความ ภาพ เอฟเฟกต์ เสียง */
export const clipTab = (page, name) =>
  page.getByRole("tablist", { name: "ค่าของคลิป" }).getByRole("tab", { name, exact: true }).click();

/** เปิดหน้าตั้งค่าที่หมวดที่ต้องการ แล้วคืนหน้าต่างนั้น */
export async function openPreferences(page, tab) {
  await page.getByRole("button", { name: "ตั้งค่าโปรแกรม", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "ตั้งค่าโปรแกรม" });
  await dialog.getByRole("tab", { name: tab, exact: true }).click();
  return dialog;
}
