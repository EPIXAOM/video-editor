// Smart Bin กับโฟลเดอร์จริงบนดิสก์
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, readdirSync, renameSync, rmSync, statSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, ffmpeg, fromMenu, launch, resetWork, work } from "./driver.mjs";

const source = join(work, "ต้นฉบับ");
const camera = join(work, "กล้อง 📷");
const many = join(work, "เยอะ");
let app;
let page;

const bin = () => page.locator("section[aria-label='ไฟล์ใน Smart Bin']");
const inProject = () => page.locator("section[aria-label='ไฟล์ในโปรเจกต์']");
const tile = (name) => bin().locator("li button", { hasText: name });
const button = (name) => page.getByRole("button", { name, exact: true });
const where = () => page.getByLabel("แหล่งไฟล์");
const status = (text) => page.getByRole("status").filter({ hasText: text }).waitFor();
const shown = (n) => page.waitForFunction((n) => (document.querySelector("li[aria-setsize]")?.ariaSetSize ?? "0") === String(n), n);
const clips = () => page.locator("[role=option][data-start]");
const size = (dir) =>
  readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((f) => f.isFile())
    .reduce((sum, f) => sum + statSync(join(f.parentPath, f.name)).size, 0);

async function open() {
  app = await launch();
  page = app.page;
  page.on("pageerror", (e) => console.log("หน้าจอผิดพลาด:", e.message));
  await button("สร้างโปรเจกต์").click();
}

before(async () => {
  resetWork();
  for (const dir of [source, camera, many]) mkdirSync(dir);
  const make = (input, output, ...extra) =>
    execFileSync(ffmpeg, ["-v", "error", "-y", "-f", "lavfi", "-i", input, ...extra, output]);
  make("testsrc2=s=1920x1080:r=30:d=4", join(source, "ทะเล.mp4"), "-c:v", "libopenh264", "-b:v", "40M");
  make("testsrc=s=320x240:r=25:d=12", join(source, "ภูเขา.mp4"), "-c:v", "libopenh264");
  make("sine=d=3:r=48000", join(source, "คลื่น.wav"));
  make("testsrc2=s=64x36:r=25:d=60", join(many, "%04d.png"));
  await open();
});
after(() => app?.crash());

test("a new file shows up by itself within 5 seconds and is not copied", async () => {
  answerDialog(camera);
  await fromMenu(page, "เพิ่ม", /^เพิ่ม Smart Bin/);
  await bin().getByText("ยังไม่มีไฟล์วิดีโอ เสียง หรือภาพ").waitFor();
  const before = size(join(work, "data"));
  copyFileSync(join(source, "ทะเล.mp4"), join(camera, "ทะเล.mp4"));
  const started = performance.now();
  await tile("ทะเล").waitFor({ timeout: 5000 });
  console.log(`ปรากฏใน ${((performance.now() - started) / 1000).toFixed(1)} วินาที`);
  await status("พบไฟล์ใหม่ 1 ไฟล์ใน กล้อง 📷");
  await page.waitForFunction(() => document.querySelector("li img")?.naturalWidth > 0);
  const grown = size(join(work, "data")) - before;
  const original = statSync(join(camera, "ทะเล.mp4")).size;
  assert.ok(original > 5_000_000 && grown < original / 5, `data grew ${grown} of ${original}`);
});

test("files are found with filters", async () => {
  mkdirSync(join(camera, "วันที่ 2"));
  copyFileSync(join(source, "ภูเขา.mp4"), join(camera, "วันที่ 2", "ภูเขา.mp4"));
  copyFileSync(join(source, "คลื่น.wav"), join(camera, "คลื่น.wav"));
  await shown(3);
  await fromMenu(page, "มุมมอง", "แสดงตัวกรอง");
  await page.getByLabel("ชนิด", { exact: true }).selectOption("video");
  await shown(2);
  await page.getByLabel("ความละเอียด").selectOption("fhd");
  await shown(1);
  await tile("ทะเล").waitFor();
  await page.getByLabel("ความละเอียด").selectOption("");
  await page.getByLabel("ความยาว").selectOption("m");
  await shown(1);
  await tile("ภูเขา").waitFor();
  await page.screenshot({ path: join(work, "bin.png") });
  await page.getByLabel("เฟรมต่อวินาที").selectOption({ label: "30 fps" });
  await bin().getByText("ไม่มีไฟล์ที่ตรงกับคำค้นหาและตัวกรอง").waitFor();
  await button("ล้างคำค้นหาและตัวกรอง").click();
  await shown(3);
  await fromMenu(page, "มุมมอง", "แสดงตัวกรอง");
});

test("a bin file goes straight to the timeline and undoes in one step", async () => {
  await tile("ทะเล").dblclick();
  await clips().first().waitFor();
  await tile("ทะเล").getByRole("img", { name: "อยู่ในโปรเจกต์แล้ว" }).waitFor();
  await page.keyboard.press("Control+Z");
  await clips().first().waitFor({ state: "detached" });
  await where().getByRole("option", { name: "ไฟล์ในโปรเจกต์ (0)" }).waitFor({ state: "attached" });
  await page.keyboard.press("Control+Y");

  // โฟลเดอร์ย่อยเปิดเข้าไปทีละชั้น เหมือนที่เห็นใน Explorer
  await button("โฟลเดอร์ วันที่ 2").dblclick();
  await shown(1);
  const crumbs = page.getByRole("navigation", { name: "ตำแหน่งโฟลเดอร์" });
  assert.deepEqual(await crumbs.getByRole("button").allTextContents(), ["กล้อง 📷", "วันที่ 2"]);
  if (process.env.VE_SHOTS) await page.screenshot({ path: join(process.env.VE_SHOTS, "bin-folder.png") });
  const from = await tile("ภูเขา").boundingBox();
  const track = await clips().first().boundingBox();
  await page.mouse.move(from.x + 40, from.y + 30);
  await page.mouse.down();
  await page.mouse.move(from.x + 80, from.y + 60, { steps: 4 });
  await page.mouse.move(track.x + track.width + 200, track.y + 20, { steps: 8 });
  await page.mouse.up();
  await page.waitForFunction(() => document.querySelectorAll("[role=option][data-start]").length === 2);

  await crumbs.getByRole("button", { name: "กล้อง 📷" }).click();
  await tile("คลื่น").click();
  await button("เพิ่มเข้าโปรเจกต์").click();
  await status("เพิ่ม 1 ไฟล์เข้าโปรเจกต์");
  await button("เพิ่มเข้าโปรเจกต์").click();
  await status("มีในโปรเจกต์อยู่แล้ว");
  await where().selectOption({ label: "ไฟล์ในโปรเจกต์ (3)" });
  await inProject().waitFor();
  await shown(3);
});

const pin = (name) => button(`เปิด ${name} ที่ปักไว้`);

test("bin folders are pinned next to project folders", async () => {
  await where().selectOption({ label: "กล้อง 📷 (3)" });
  await button("โฟลเดอร์ วันที่ 2").click({ button: "right" });
  await page.getByRole("menuitem", { name: "ปักโฟลเดอร์ไว้บนแถบ" }).click();
  await pin("วันที่ 2").waitFor();
  const box = await bin().boundingBox();
  await page.mouse.click(box.x + 5, box.y + box.height - 80, { button: "right" });
  await page.getByRole("menuitem", { name: "ปักโฟลเดอร์ไว้บนแถบ" }).click();
  await pin("กล้อง 📷").waitFor();
  await where().selectOption({ label: "ไฟล์ในโปรเจกต์ (3)" });
  await inProject().waitFor();
  await pin("วันที่ 2").click();
  await tile("ภูเขา").waitFor();
  await shown(1);
  if (process.env.VE_SHOTS) await page.screenshot({ path: join(process.env.VE_SHOTS, "bin-pins.png") });
  await pin("กล้อง 📷").click();
  await shown(3);
});

test("a bin folder is added to the project with its subfolders", async () => {
  mkdirSync(join(camera, "งานแต่ง", "พิธี"), { recursive: true });
  copyFileSync(join(source, "คลื่น.wav"), join(camera, "งานแต่ง", "เพลง.wav"));
  copyFileSync(join(source, "คลื่น.wav"), join(camera, "งานแต่ง", "พิธี", "เสียงพูด.wav"));
  await where().selectOption({ label: "กล้อง 📷 (5)" });
  const wedding = button("โฟลเดอร์ งานแต่ง");
  await wedding.getByText("2 ไฟล์ · 1 โฟลเดอร์").waitFor();
  if (process.env.VE_SHOTS) await page.screenshot({ path: join(process.env.VE_SHOTS, "bin-root.png") });
  await wedding.click({ button: "right" });
  await page.getByRole("menuitem", { name: "เพิ่มเข้าโปรเจกต์" }).click();
  await status("เพิ่ม 2 ไฟล์เข้าโปรเจกต์");
  await where().selectOption({ label: "ไฟล์ในโปรเจกต์ (5)" });
  await shown(4);
  await button("โฟลเดอร์ งานแต่ง").dblclick();
  await button("โฟลเดอร์ พิธี").getByText("1 ไฟล์").waitFor();
  await inProject().locator("li button", { hasText: "เพลง.wav" }).waitFor();

  // โฟลเดอร์ที่เปิดอยู่หายไปจากดิสก์ กลับไปชั้นนอกที่ยังมีอยู่ และโปรเจกต์ยังอยู่โฟลเดอร์เดิม
  await where().selectOption({ label: "กล้อง 📷 (5)" });
  await button("โฟลเดอร์ งานแต่ง").dblclick();
  await button("โฟลเดอร์ พิธี").dblclick();
  await tile("เสียงพูด").waitFor();
  rmSync(join(camera, "งานแต่ง", "พิธี"), { recursive: true });
  await tile("เพลง").waitFor();
  await shown(1);
  await where().selectOption({ label: "ไฟล์ในโปรเจกต์ (5)" });
  await button("โฟลเดอร์ พิธี").waitFor();
  rmSync(join(camera, "งานแต่ง"), { recursive: true });
  await page.evaluate(() => document.activeElement?.blur());
  await page.keyboard.press("Control+Z");
  await shown(3);
});

test("deleting a used file is noticed without touching the window", async () => {
  renameSync(join(camera, "วันที่ 2", "ภูเขา.mp4"), join(source, "ย้าย.mp4"));
  await inProject().getByText("ไม่พบ 1 ไฟล์ที่ตำแหน่งเดิม").waitFor();
  await where().selectOption({ label: "กล้อง 📷 (2)" });
  await shown(2);
});

test("a folder that disappears is explained and comes back", async () => {
  // ตัวเล่นอาจกำลังปล่อยไฟล์ จึงลองซ้ำได้
  for (let tries = 0; ; tries++) {
    try {
      renameSync(camera, `${camera}.ถอด`);
      break;
    } catch (e) {
      if (tries > 20) throw e;
      await page.waitForTimeout(100);
    }
  }
  await bin().getByText("ไม่พบโฟลเดอร์นี้").waitFor();
  renameSync(`${camera}.ถอด`, camera);
  await shown(2);
});

test("a large folder does not delay a new file elsewhere", async () => {
  answerDialog(many);
  await fromMenu(page, "เพิ่ม", /^เพิ่ม Smart Bin/);
  await bin().getByText(/กำลังอ่านอีก/).waitFor();
  await page.screenshot({ path: join(work, "scanning.png") });
  copyFileSync(join(source, "คลื่น.wav"), join(camera, "ใหม่.wav"));
  const started = performance.now();
  await status("พบไฟล์ใหม่ 1 ไฟล์ใน กล้อง 📷");
  const seconds = (performance.now() - started) / 1000;
  console.log(`ระหว่างอ่านโฟลเดอร์ใหญ่ ไฟล์ใหม่ปรากฏใน ${seconds.toFixed(1)} วินาที`);
  assert.ok(seconds < 5);
  assert.ok(await bin().getByText(/กำลังอ่านอีก/).isVisible(), "the large folder is still being read");
  await page.waitForFunction(() => document.querySelector("li[aria-setsize]")?.ariaSetSize === "1500", null, { timeout: 120_000 });
  console.log(`อ่าน 1,500 ภาพใน ${((performance.now() - started) / 1000).toFixed(0)} วินาที`);
});

test("bins are remembered after a restart, and removing one keeps the files", async () => {
  await app.crash();
  await open();
  const started = performance.now();
  await where().selectOption({ label: "เยอะ (1500)" });
  await shown(1500);
  console.log(`เปิดครั้งต่อไปแสดงใน ${(performance.now() - started).toFixed(0)} ms`);
  assert.equal(await bin().getByText(/กำลังอ่านอีก/).count(), 0, "nothing is read again");
  // ปุ่มที่ปักไว้ยังอยู่ และโฟลเดอร์ที่ไม่มีไฟล์แล้วพาไปชั้นนอกพร้อมบอกเหตุผล
  await pin("วันที่ 2").click();
  await status("ไม่พบโฟลเดอร์ “วันที่ 2” ในเครื่องแล้ว");
  await tile("ทะเล").waitFor();
  await fromMenu(page, "เพิ่ม", "นำโฟลเดอร์ออกจาก Smart Bin");
  await pin("วันที่ 2").waitFor({ state: "detached" });
  assert.equal(await pin("กล้อง 📷").count(), 0);
  await where().selectOption({ label: "เยอะ (1500)" });
  await shown(1500);
  await fromMenu(page, "เพิ่ม", "นำโฟลเดอร์ออกจาก Smart Bin");
  await status("ไฟล์ในเครื่องยังอยู่ครบ");
  assert.equal(await where().getByRole("option", { name: /เยอะ/ }).count(), 0);
  assert.equal(readdirSync(many).length, 1500);
  rmSync(many, { recursive: true });
});
