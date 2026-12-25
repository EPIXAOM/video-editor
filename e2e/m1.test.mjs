import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { before, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { answerDialog, dropFiles, ffmpeg, fromMenu, launch, resetWork, searchBox, work } from "./driver.mjs";

const media = join(work, "สื่อ ของฉัน");
const clip = join(media, "คลิป 2 🎬 & 'x'.mp4");
const clip10 = join(media, "คลิป 10.mp4");
const sound = join(media, "เสียง.wav");
const picture = join(media, "Logo.png");
const broken = join(media, "เสีย.mp4");
const project = join(work, "งานของฉัน.rvproj");
const many = join(work, "many");
let app;
let page;

const items = () => page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li");
/** รายการยาววาดเฉพาะที่มองเห็น จึงอ่านจำนวนจากคุณสมบัติ */
const total = () => items().first().evaluate((li) => Number(li.ariaSetSize));
const button = (name) => page.getByRole("button", { name, exact: true });
const names = () => items().locator("button").evaluateAll((all) => all.map((b) => b.title.split("\\").pop()));

before(async () => {
  resetWork();
  mkdirSync(media);
  mkdirSync(many);
  const make = (input, output, ...extra) =>
    execFileSync(ffmpeg, ["-v", "error", "-y", "-f", "lavfi", "-i", input, ...extra, output]);
  make("testsrc2=s=640x360:r=30:d=2", clip, "-c:v", "libopenh264");
  make("testsrc2=s=320x240:r=25:d=5", clip10, "-c:v", "libopenh264");
  make("sine=d=3:r=48000", sound);
  make("color=red:s=100x100", picture, "-frames:v", "1");
  writeFileSync(broken, "not a video");
  for (let i = 0; i < 400; i++) copyFileSync(clip, join(many, `${i}.mp4`));
  app = await launch();
  page = app.page;
});

test("create a project and import files with Thai and emoji names", async () => {
  await page.getByLabel("ชื่อ", { exact: true }).fill("งานแรก");
  await button("สร้างโปรเจกต์").click();
  await page.getByText("ลากไฟล์มาวางที่นี่เพื่อเริ่ม").waitFor();
  answerDialog(clip, clip10, sound, picture);
  await page.keyboard.press("Control+I");
  await page.getByText("เพิ่ม 4 ไฟล์").waitFor();
  assert.equal(await items().count(), 4);
  await page.waitForFunction(
    () => [...document.querySelectorAll("li img")].filter((i) => i.naturalWidth > 0).length === 3,
  );
});

test("search, sort, list view and details", async () => {
  await (await searchBox(page)).fill("คลิป");
  await fromMenu(page, "มุมมอง", "ชื่อ");
  assert.deepEqual(await names(), ["คลิป 2 🎬 & 'x'.mp4", "คลิป 10.mp4"]);
  await (await searchBox(page)).fill("");
  await fromMenu(page, "มุมมอง", "แบบรายการ");
  assert.equal(await items().count(), 4);
  await items().filter({ hasText: "คลิป 2" }).locator("button").click();
  const details = page.getByLabel("รายละเอียด", { exact: true });
  await details.getByText("640×360").waitFor();
  await details.getByText("0:02").waitFor();
  await fromMenu(page, "มุมมอง", "แบบภาพ");
});

test("one bad file is explained and the others still import", async () => {
  answerDialog(broken, clip, join(media, "ไม่มี.mp4"));
  await fromMenu(page, "เพิ่ม", "นำเข้าไฟล์");
  const report = page.getByRole("dialog");
  await report.getByText("นำเข้าไม่ได้ 2 ไฟล์").waitFor();
  await report.getByText("ไฟล์อาจเสียหาย").waitFor();
  await report.getByText("ไม่พบไฟล์ อาจถูกย้าย").waitFor();
  await report.getByRole("button", { name: "เข้าใจแล้ว" }).click();
  assert.equal(await items().count(), 4);
});

test("context menu, delete key, undo and redo", async () => {
  await items().first().locator("button").click({ button: "right" });
  await page.getByRole("menuitem", { name: "นำออกจากโปรเจกต์" }).click();
  await page.waitForFunction(() => document.querySelectorAll("li").length === 3);
  await items().first().locator("button").click();
  await items().last().locator("button").click({ modifiers: ["Shift"] });
  await page.keyboard.press("Delete");
  await page.getByText("ลากไฟล์มาวางที่นี่เพื่อเริ่ม").waitFor();
  await page.keyboard.press("Control+Z");
  await page.keyboard.press("Control+Z");
  await page.waitForFunction(() => document.querySelectorAll("li").length === 4);
  await page.keyboard.press("Control+Y");
  await page.waitForFunction(() => document.querySelectorAll("li").length === 3);
  await page.keyboard.press("Control+Z");
  await page.waitForFunction(() => document.querySelectorAll("li").length === 4);
  assert.ok(existsSync(clip), "original file is untouched");
});

test("the details panel can be resized", async () => {
  const panel = page.getByLabel("รายละเอียด", { exact: true });
  const before = (await panel.boundingBox()).width;
  const bar = await page.getByRole("separator", { name: "ปรับความกว้างของแผงรายละเอียด" }).boundingBox();
  await page.mouse.move(bar.x + 2, bar.y + 200);
  await page.mouse.down();
  await page.mouse.move(bar.x - 80, bar.y + 200, { steps: 5 });
  await page.mouse.up();
  const after = (await panel.boundingBox()).width;
  assert.ok(after > before + 60, `${before} -> ${after}`);
});

test("save, go home and reopen from the recent list", async () => {
  answerDialog(project);
  await page.keyboard.press("Control+S");
  await page.getByText("บันทึกแล้ว").waitFor();
  const saved = JSON.parse(readFileSync(project, "utf8"));
  assert.equal(saved.schemaVersion, 11);
  assert.equal(saved.project.media.length, 4);
  await button("หน้าแรก").click();
  await page.getByRole("button", { name: /งานของฉัน/ }).click();
  await page.getByRole("heading", { name: "งานของฉัน", exact: true }).waitFor();
  assert.equal(await items().count(), 4);
});

test("dropping 50 files keeps the window responsive", async () => {
  const files = Array.from({ length: 50 }, (_, i) => join(many, `${i}.mp4`));
  await page.evaluate(() => {
    window.gap = 0;
    let last = performance.now();
    window.watching = true;
    const tick = () => {
      const now = performance.now();
      window.gap = Math.max(window.gap, now - last);
      last = now;
      if (window.watching) requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
  const started = performance.now();
  await dropFiles(page, files);
  await page.getByText("เพิ่ม 50 ไฟล์").waitFor({ timeout: 60_000 });
  const seconds = ((performance.now() - started) / 1000).toFixed(1);
  const gap = await page.evaluate(() => ((window.watching = false), Math.round(window.gap)));
  console.log(`50 files in ${seconds}s, longest frame ${gap} ms`);
  assert.equal(await total(), 54);
  assert.ok(gap < 200, `window froze for ${gap} ms`);
});

test("an import can be cancelled", async () => {
  await dropFiles(page, readdirSync(many).map((f) => join(many, f)));
  await page.getByRole("button", { name: "ยกเลิก" }).click();
  await page.getByText("ยกเลิกแล้ว ไม่มีไฟล์ถูกเพิ่ม").waitFor();
  assert.equal(await total(), 54);
});

test("work is offered back after a crash", async () => {
  await sleep(6000); // Auto Save ทำงานทุก 5 วินาที
  await app.crash();
  assert.equal(JSON.parse(readFileSync(project, "utf8")).project.media.length, 4);
  app = await launch();
  page = app.page;
  await page.getByText("มีงานที่ยังไม่ได้บันทึก").waitFor();
  await page.getByText("54 ไฟล์").waitFor();
  await page.screenshot({ path: join(work, "start.png") });
  await button("กู้คืน").click();
  await page.waitForFunction(() => document.querySelector("li")?.ariaSetSize === "54");
  await page.keyboard.press("Control+S");
  await page.getByText("บันทึกแล้ว").waitFor();
  assert.equal(JSON.parse(readFileSync(project, "utf8")).project.media.length, 54);
  assert.deepEqual(readdirSync(join(work, "data/recovery")), []);
});

test("a missing original is flagged when the project opens", async () => {
  await button("หน้าแรก").click();
  renameSync(sound, `${sound}.moved`);
  await page.getByRole("button", { name: /งานของฉัน/ }).click();
  await page.getByText("ไม่พบไฟล์", { exact: true }).waitFor();
  assert.equal(await page.getByText("ไม่พบไฟล์", { exact: true }).count(), 1);
});

test("a damaged project shows a clear message", async () => {
  const bad = join(work, "พัง.rvproj");
  writeFileSync(bad, '{"schemaVersion":1,');
  answerDialog(bad);
  await page.keyboard.press("Control+O");
  await page.getByText("ไฟล์โปรเจกต์เสียหายหรือไม่ใช่ไฟล์ของโปรแกรมนี้").waitFor();
  assert.equal(await total(), 54, "the open project stays open");
  await items().first().locator("button").click();
  await page.screenshot({ path: join(work, "error.png") });
});

test("closing with unsaved work asks first", async () => {
  await items().first().locator("button").click();
  await page.keyboard.press("Delete");
  await page.waitForFunction(() => document.querySelector("li")?.ariaSetSize === "53");
  app.clickClose();
  const dialog = page.getByRole("dialog");
  await dialog.getByRole("button", { name: "ยกเลิก" }).click();
  assert.equal(await total(), 53);
  await page.screenshot({ path: join(work, "editor.png") });
  app.clickClose();
  await dialog.getByRole("button", { name: "ไม่บันทึก" }).click();
  await app.exited;
  assert.deepEqual(readdirSync(join(work, "data/recovery")), []);
  assert.equal(JSON.parse(readFileSync(project, "utf8")).project.media.length, 54);
});
