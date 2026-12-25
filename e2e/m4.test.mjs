import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { answerDialog, dropFiles, ffmpeg, fromMenu, launch, resetWork, searchBox, work } from "./driver.mjs";

const trip = join(work, "ทริป 🌊");
const moved = join(work, "ย้ายแล้ว", "ทริป 🌊");
const many = join(work, "many");
const project = join(work, "งาน M4.rvproj");
const COUNT = 5000;
let app;
let page;

const list = () => page.locator("section[aria-label='ไฟล์ในโปรเจกต์']");
const tile = (name) => list().locator("li button", { hasText: name });
const button = (name) => page.getByRole("button", { name, exact: true });
const total = (n) => page.waitForFunction((n) => document.querySelector("li[aria-setsize]")?.ariaSetSize === String(n), n);
const status = (text) => page.getByRole("status").filter({ hasText: text }).waitFor();
const timecode = () => page.getByTestId("timecode").textContent();
const details = () => page.getByLabel("รายละเอียด", { exact: true });

before(async () => {
  resetWork();
  for (const folder of [join(trip, "วันที่ 1"), join(trip, "วันที่ 2"), many, join(work, "ว่าง")]) {
    mkdirSync(folder, { recursive: true });
  }
  const make = (input, output, ...extra) =>
    execFileSync(ffmpeg, ["-v", "error", "-y", "-f", "lavfi", "-i", input, ...extra, output]);
  make("testsrc2=s=640x360:r=30:d=4", join(trip, "วันที่ 1", "ทะเล.mp4"), "-c:v", "libopenh264");
  make("testsrc=s=320x240:r=30:d=2", join(trip, "วันที่ 2", "ภูเขา.mp4"), "-c:v", "libopenh264");
  make("sine=d=3:r=48000", join(trip, "คลื่น.WAV"));
  writeFileSync(join(trip, "อ่านก่อน.txt"), "not media");
  make(`testsrc2=s=64x36:r=25:d=${COUNT / 25}`, join(many, "ภาพ %04d.png"));
  app = await launch();
  page = app.page;
  page.on("pageerror", (e) => console.log("หน้าจอผิดพลาด:", e.message));
});

after(() => app?.crash());

test("a folder is imported with its subfolders and without other files", async () => {
  await button("สร้างโปรเจกต์").click();
  answerDialog(join(work, "ว่าง"));
  await button("นำเข้าทั้งโฟลเดอร์").first().click();
  await page.getByRole("alert").getByText("ไม่พบไฟล์วิดีโอ เสียง หรือภาพในโฟลเดอร์นี้").waitFor();
  answerDialog(trip);
  await page.keyboard.press("Control+Shift+I");
  await status("เพิ่ม 3 ไฟล์");
  await total(1);
  await dropFiles(page, [trip]);
  await status("ข้าม 3 ไฟล์ที่มีอยู่แล้ว");
  await total(1);
  // ข้อถัดไปใช้ไฟล์แบบไม่มีโฟลเดอร์
  await page.keyboard.press("Control+Z");
  await page.getByText("ลากไฟล์มาวางที่นี่เพื่อเริ่ม").waitFor();
  await dropFiles(page, [join(trip, "คลื่น.WAV"), join(trip, "วันที่ 1", "ทะเล.mp4"), join(trip, "วันที่ 2", "ภูเขา.mp4")]);
  await total(3);
});

test("changing the frame rate keeps the time and can be undone", async () => {
  await tile("ทะเล").dblclick();
  await page.getByText("/ 00:00:04:00").waitFor();
  await page.keyboard.press("End");
  await page.waitForFunction(() => document.querySelector("[data-testid=timecode]").textContent === "00:00:04:00");
  await page.keyboard.press("ArrowLeft");
  assert.equal(await timecode(), "00:00:03:29");
  await page.getByRole("toolbar").getByRole("button", { name: "แก้ค่าโปรเจกต์" }).click();
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("เฟรมต่อวินาที").selectOption("60/1");
  await dialog.getByText("คลิปบน Timeline จะอยู่ที่เวลาเดิม").waitFor();
  await dialog.getByLabel("ขนาดภาพ").selectOption({ label: "จัตุรัส (1080×1080)" });
  await page.screenshot({ path: join(work, "settings.png") });
  await button("ใช้ค่านี้").click();
  const box = await list().boundingBox();
  await page.mouse.click(box.x + 40, box.y + box.height - 8);
  await details().getByText("1080×1080").waitFor();
  await page.waitForFunction(() => document.querySelector("[data-testid=timecode]").textContent === "00:00:03:58");
  await page.waitForFunction(() => {
    const canvas = document.querySelector("canvas");
    return canvas.width === canvas.height && canvas.dataset.frame === "238";
  });
  await page.keyboard.press("Control+Z");
  await details().getByText("1920×1080").waitFor();
  await page.waitForFunction(() => document.querySelector("[data-testid=timecode]").textContent === "00:00:03:29");
});

test("an earlier version can be brought back without touching the file", async () => {
  answerDialog(project);
  await page.keyboard.press("Control+S");
  await status("บันทึกแล้ว");
  await tile("ภูเขา").dblclick();
  await page.getByText("/ 00:00:06:00").waitFor();
  await page.keyboard.press("Control+S");
  await status("บันทึกแล้ว");
  const saved = readFileSync(project, "utf8");
  await button("เวอร์ชันก่อนหน้า").click();
  await page.getByText("1 คลิป · ยาว 0:04").waitFor();
  await page.screenshot({ path: join(work, "versions.png") });
  await button("ใช้เวอร์ชันนี้").click();
  await status("เปลี่ยนเป็นเวอร์ชันที่เลือกแล้ว");
  await page.getByText("/ 00:00:04:00").waitFor();
  assert.equal(readFileSync(project, "utf8"), saved);
  await page.keyboard.press("Control+Z");
  await page.getByText("/ 00:00:06:00").waitFor();
});

test("after moving a folder, pointing at one file finds the others", async () => {
  mkdirSync(join(work, "ย้ายแล้ว"));
  // โปรแกรมอาจกำลังอ่านภาพหลัง Ctrl+Z แต่ต้องปล่อยไฟล์ในไม่ช้า
  for (let tries = 0; ; tries++) {
    try {
      renameSync(trip, moved);
      break;
    } catch (e) {
      if (tries === 20) throw e;
      await sleep(100);
    }
  }
  await page.evaluate(() => dispatchEvent(new Event("focus")));
  await list().getByText("ไม่พบ 3 ไฟล์ที่ตำแหน่งเดิม").waitFor();
  await tile("คลื่น").click();
  await page.screenshot({ path: join(work, "missing.png") });
  answerDialog(join(moved, "วันที่ 1", "ทะเล.mp4"));
  await details().getByRole("button", { name: "ค้นหาไฟล์ที่ย้ายไป" }).click();
  await page.getByRole("alert").getByText("ใช้ไฟล์นี้แทนไม่ได้").waitFor();

  await tile("ทะเล").click();
  await details().getByRole("button", { name: "ค้นหาไฟล์ที่ย้ายไป" }).click();
  await status("จับคู่ไฟล์อื่นให้อีก 2 ไฟล์");
  await list().getByText("ที่ตำแหน่งเดิม").waitFor({ state: "detached" });
  await details().getByText("ข้อมูลเพิ่มเติม").click();
  await details().getByText("ย้ายแล้ว").waitFor();
  await page.keyboard.press("Home");
  await page.waitForFunction(() => document.querySelector("canvas").dataset.frame === "0");
  assert.equal(await page.getByRole("alert").count(), 0);
  await page.keyboard.press("Control+Z");
  await list().getByText("ไม่พบ 3 ไฟล์ที่ตำแหน่งเดิม").waitFor();
  await page.keyboard.press("Control+Y");
  await list().getByText("ที่ตำแหน่งเดิม").waitFor({ state: "detached" });
});

test("5,000 files import and scroll without freezing", async () => {
  const started = performance.now();
  answerDialog(many);
  await page.keyboard.press("Control+Shift+I");
  await button("โฟลเดอร์ many").waitFor({ timeout: 180_000 });
  await button("โฟลเดอร์ many").dblclick();
  await total(COUNT);
  console.log(`import: ${((performance.now() - started) / 1000).toFixed(1)} s`);
  assert.ok((await list().locator("li").count()) < 120, "only nearby items are drawn");
  for (const layout of ["แบบภาพ", "แบบรายการ"]) {
    await fromMenu(page, "มุมมอง", layout);
    const gaps = await page.evaluate(async () => {
      const box = document.querySelector("section[aria-label='ไฟล์ในโปรเจกต์'] ul").parentElement;
      const gaps = [];
      const step = box.scrollHeight / 300;
      let last = await new Promise(requestAnimationFrame);
      for (let i = 0; i < 300; i++) {
        box.scrollTop += step;
        const now = await new Promise(requestAnimationFrame);
        gaps.push(now - last);
        last = now;
      }
      return gaps.sort((a, b) => a - b);
    });
    const [p95, worst] = [gaps[Math.floor(gaps.length * 0.95)], gaps.at(-1)];
    console.log(`${layout}: 95% ของเฟรมใช้ไม่เกิน ${p95.toFixed(1)} ms นานสุด ${worst.toFixed(1)} ms`);
    assert.ok(p95 < 34 && worst < 200, `${p95} ${worst}`);
    await tile("ภาพ 5000").waitFor();
  }
  await page.waitForFunction(() => [...document.querySelectorAll("li img")].some((i) => i.naturalWidth > 0));

  const edit = await page.evaluate(async () => {
    await window.__TAURI_INTERNALS__.invoke("undo");
    const begin = performance.now();
    await window.__TAURI_INTERNALS__.invoke("redo");
    return performance.now() - begin;
  });
  console.log(`redo of the import: ${edit.toFixed(0)} ms`);
  await (await searchBox(page)).fill("4321");
  await total(1);
});
