// Proxy, คุณภาพ Preview, Waveform และการตั้งค่า กับวิดีโอ 4K
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { answerDialog, ffmpeg, fromMenu, launch, openPreferences, resetWork, work } from "./driver.mjs";

const SECONDS = 12;
const film = join(work, "ภูเขา 4K.mp4");
const film2 = join(work, "ทะเล 4K.mp4");
const small = join(work, "เล็ก.mp4");
const proxies = join(work, "data", "proxies");
let app;
let page;

const button = (name) => page.getByRole("button", { name, exact: true });
const tile = (name) => page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button", { hasText: name });
const dialog = () => page.locator("dialog");
const status = (text) => page.getByRole("status").filter({ hasText: text }).waitFor();
const quality = () => page.locator("section[aria-label='จอภาพ']").getByLabel("คุณภาพ Preview");
const made = () => (existsSync(proxies) ? readdirSync(proxies).filter((f) => !f.includes("partial")) : []);
const badge = (name) => tile(name).getByTitle("มี Proxy แล้ว");

async function importFiles(...paths) {
  answerDialog(...paths);
  await fromMenu(page, "เพิ่ม", "นำเข้าไฟล์");
}

async function commandLines() {
  const script = `[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-CimInstance Win32_Process -Filter 'ParentProcessId=${app.pid}' | Where-Object Name -eq 'ffmpeg.exe' | ForEach-Object CommandLine`;
  return execFileSync("powershell", ["-NoProfile", "-Command", script]).toString().split(/\r?\n/).filter(Boolean);
}

/** เล่นแล้วนับเฟรมที่ไปถึงจอจริง */
async function play(seconds) {
  await page.keyboard.press("Home");
  const seen = page.evaluate((ms) => new Promise((done) => {
    const canvas = document.querySelector("section[aria-label='จอภาพ'] canvas");
    const frames = [];
    const watch = new MutationObserver(() => frames.push([Number(canvas.dataset.frame), performance.now()]));
    watch.observe(canvas, { attributeFilter: ["data-frame"] });
    setTimeout(() => {
      watch.disconnect();
      done({ frames, width: canvas.width });
    }, ms);
  }), seconds * 1000 + 2500);
  await page.keyboard.press("Space");
  await sleep(1500);
  const lines = await commandLines();
  await sleep(seconds * 1000 - 1500);
  await page.keyboard.press("Space");
  const { frames, width } = await seen;
  // ก่อนเฟรม 0 คือภาพที่ค้างจากตำแหน่งเดิม
  const moving = frames.slice(frames.findIndex(([f]) => f === 0)).filter(([f]) => f > 0);
  const numbers = new Set(moving.map(([f]) => f));
  const span = moving.at(-1)[0] - moving[0][0] + 1;
  const time = (moving.at(-1)[1] - moving[0][1]) / 1000;
  return { width, shown: numbers.size, span, fps: (span - 1) / time, lines };
}

before(async () => {
  resetWork();
  mkdirSync(join(work, "out"));
  const make = (input, output, ...extra) =>
    execFileSync(ffmpeg, ["-v", "error", "-y", "-f", "lavfi", "-i", input, ...extra, output]);
  // เสียงดังเฉพาะครึ่งหลัง
  const sound = ["-f", "lavfi", "-i", `aevalsrc='0.004*sin(880*PI*t)*gte(t,${SECONDS / 2})':s=48000:d=${SECONDS}`, "-c:a", "aac"];
  const h264 = ["-c:v", "libopenh264", "-b:v", "50M", "-g", "600"];
  make(`testsrc2=s=3840x2160:r=30:d=${SECONDS}`, film, ...sound, ...h264);
  make(`testsrc=s=3840x2160:r=30:d=${SECONDS}`, film2, ...h264);
  make("testsrc2=s=1280x720:r=30:d=2", small, "-c:v", "libopenh264");
  app = await launch();
  page = app.page;
  page.on("pageerror", (e) => console.log("หน้าจอผิดพลาด:", e.message));
});
after(() => app?.crash());

test("a 4K file gets a proxy by itself, a small one does not", async () => {
  await button("สร้างโปรเจกต์").click();
  await importFiles(film, small);
  await page.getByLabel("ความคืบหน้าการสร้าง Proxy").waitFor();
  await page.screenshot({ path: join(work, "proxy-making.png") });
  const started = performance.now();
  await badge("ภูเขา").waitFor({ timeout: 60_000 });
  console.log(`สร้าง Proxy ของ 4K ${SECONDS} วินาที ใช้ ${((performance.now() - started) / 1000).toFixed(1)} วินาที`);
  assert.equal(made().length, 1);
  await tile("เล็ก").click({ button: "right" });
  await page.getByRole("menuitem", { name: /สร้าง Proxy/ }).click();
  await status("ไม่ต้องสร้าง Proxy");
});

test("4K plays through the proxy at 30 fps in every quality", async () => {
  await tile("ภูเขา").dblclick();
  await page.locator("[role=option][data-start]").first().waitFor();
  for (const [value, width] of [["half", 960], ["full", 1920], ["quarter", 480]]) {
    await quality().selectOption(value);
    await page.waitForFunction((w) => document.querySelector("section[aria-label='จอภาพ'] canvas").width === w, width);
    const seen = await play(5);
    console.log(`${value}: กว้าง ${seen.width} เห็น ${seen.shown} จาก ${seen.span} เฟรม ${seen.fps.toFixed(1)} fps`);
    assert.equal(seen.width, width);
    assert.ok(seen.shown >= seen.span * 0.98, "frames were skipped");
    assert.ok(Math.abs(seen.fps - 30) < 0.5);
    const video = seen.lines.filter((l) => l.includes("rawvideo"));
    assert.ok(video.length > 0 && video.every((l) => l.includes("proxies")), video.join("\n"));
  }
  await quality().selectOption("half");
});

test("export reads the original file, not the proxy", async () => {
  await button("ส่งออก").click();
  await dialog().getByLabel("เข้ารหัสด้วย").selectOption("software");
  answerDialog(join(work, "out", "ผล.mp4"));
  await dialog().getByRole("button", { name: "เลือกที่บันทึกแล้วส่งออก" }).click();
  let lines = [];
  for (let i = 0; i < 20 && !lines.some((l) => l.includes("rawvideo") && l.includes("ภูเขา 4K.mp4")); i++) lines = await commandLines();
  assert.ok(lines.some((l) => l.includes("ภูเขา 4K.mp4")), lines.join("\n"));
  assert.ok(lines.every((l) => !l.includes("proxies")), lines.join("\n"));
  await dialog().getByRole("button", { name: "ยกเลิกการส่งออก" }).click();
  await dialog().getByText("ยกเลิกแล้ว").waitFor();
  await page.keyboard.press("Escape");
});

test("the waveform is quiet then loud, exactly where the sound is", async () => {
  await page.keyboard.press("Shift+Z");
  await page.waitForFunction(() => document.querySelector("[data-testid=waveform]")?.dataset.ready);
  const read = () => page.evaluate(() => {
    const canvas = document.querySelector("[data-testid=waveform]");
    const { data, width, height } = canvas.getContext("2d").getImageData(0, 0, canvas.width, canvas.height);
    const tall = Array.from({ length: width }, (_, x) =>
      Array.from({ length: height }, (_, y) => data[(y * width + x) * 4 + 3] > 0).filter(Boolean).length);
    return { change: tall.findIndex((t) => t > 2) / width, width };
  });
  const whole = await read();
  assert.ok(Math.abs(whole.change - 0.5) < 0.01, `sound starts at ${whole.change}`);
  await page.screenshot({ path: join(work, "waveform.png") });

  // ขยายมาก ๆ ต้องไม่วาด canvas กว้างเท่าทั้งคลิป และตัดแล้วต้องเลื่อนตามต้นฉบับ
  for (let i = 0; i < 8; i++) await page.keyboard.press("Equal");
  await page.waitForFunction(() => document.querySelector("[data-testid=waveform]")?.clientWidth > 1000);
  assert.ok((await read()).width < 2500);
  await page.keyboard.press("Shift+Z");
  await page.keyboard.press("Home");
  for (let i = 0; i < 90; i++) await page.keyboard.press("ArrowRight");
  await page.keyboard.press("KeyS");
  await page.locator("[role=listbox][aria-label='เสียง 1'] [role=option]").first().click();
  await page.keyboard.press("Delete");
  await page.waitForFunction(() => document.querySelectorAll("[data-testid=waveform]").length === 1);
  // เหลือวินาทีที่ 3 ถึง 12 เสียงจึงเริ่มที่หนึ่งในสาม
  await sleep(300);
  const cut = await read();
  assert.ok(Math.abs(cut.change - 1 / 3) < 0.01, `after the cut ${cut.change}`);
});

test("cancelling stops the work and leaves nothing behind", async () => {
  await importFiles(film2);
  await page.getByText(/กำลังสร้าง Proxy [1-9]/).waitFor({ timeout: 30_000 });
  await page.locator("section[aria-label='ไฟล์ในโปรเจกต์']").getByRole("button", { name: "ยกเลิก", exact: true }).click();
  await page.getByLabel("ความคืบหน้าการสร้าง Proxy").waitFor({ state: "detached" });
  assert.equal(readdirSync(proxies).length, 1);
  await tile("เล็ก").click();
  await page.keyboard.press("E");
  await sleep(1000);
  assert.equal(await page.getByLabel("ความคืบหน้าการสร้าง Proxy").count(), 0, "not started again after an edit");
  await tile("ทะเล").click({ button: "right" });
  await page.getByRole("menuitem", { name: /สร้าง Proxy/ }).click();
  await badge("ทะเล").waitFor({ timeout: 60_000 });
});

test("preferences take effect, are remembered, and the cache can be emptied", async () => {
  await openPreferences(page, "พื้นที่และ Proxy");
  await dialog().getByTestId("cache-size").getByText(/ใช้อยู่ .*MB/).waitFor();
  await page.screenshot({ path: join(work, "preferences.png") });
  await dialog().getByLabel("เล่นด้วย Proxy").uncheck();
  await dialog().getByLabel("สร้าง Proxy ให้เอง").uncheck();
  await dialog().getByLabel("ใช้พื้นที่ไม่เกิน").selectOption("50");
  await dialog().getByRole("button", { name: "ปิด", exact: true }).click();
  const seen = await play(3);
  console.log(`ไม่ใช้ Proxy: เห็น ${seen.shown} จาก ${seen.span} เฟรม`);
  assert.ok(seen.lines.filter((l) => l.includes("rawvideo")).every((l) => l.includes("4K.mp4")), seen.lines.join("\n"));

  await openPreferences(page, "พื้นที่และ Proxy");
  await dialog().getByRole("button", { name: "ลบไฟล์ชั่วคราว" }).click();
  await dialog().getByText("ใช้อยู่ 0").waitFor();
  assert.equal(made().length, 0);
  await dialog().getByRole("button", { name: "ปิด", exact: true }).click();
  await badge("ภูเขา").waitFor({ state: "detached" });
  assert.ok(existsSync(film), "originals stay");

  await app.crash();
  app = await launch();
  page = app.page;
  await button("ตั้งค่าโปรแกรม").click();
  await dialog().getByRole("tab", { name: "พื้นที่และ Proxy" }).click();
  assert.equal(await dialog().getByLabel("ใช้พื้นที่ไม่เกิน").inputValue(), "50");
  assert.equal(await dialog().getByLabel("เล่นด้วย Proxy").isChecked(), false);
});
