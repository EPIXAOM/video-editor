import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, renameSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { answerDialog, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const media = join(work, "สื่อ");
const numbered = join(media, "เลขเฟรม 🎬.mp4");
const picture = join(media, "ภาพ.png");
const project = join(work, "ตัดต่อ.rvproj");
const FRAMES = 180;
let app;
let page;
let original;

const hash = (path) => createHash("sha256").update(readFileSync(path)).digest("hex");
const button = (name) => page.getByRole("button", { name, exact: true });
const tile = (name) => page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button", { hasText: name });
const track = (name) => page.getByRole("listbox", { name });
const ranges = (name = "ภาพ 1") =>
  track(name).getByRole("option").evaluateAll((all) => all.map((c) => [+c.dataset.start, +c.dataset.end]));
const waitRanges = async (expected, name) => {
  const wanted = JSON.stringify(expected);
  for (let i = 0; i < 40; i++) {
    if (JSON.stringify(await ranges(name)) === wanted) return;
    await sleep(50);
  }
  assert.deepEqual(await ranges(name), expected);
};
const timecode = (f) => `00:00:${String(Math.floor(f / 30)).padStart(2, "0")}:${String(f % 30).padStart(2, "0")}`;
const press = async (key, times) => {
  for (let i = 0; i < times; i++) await page.keyboard.press(key);
};
const canvas = () => page.locator("section[aria-label='จอภาพ'] canvas");

/** อ่านหมายเลขที่ฝังในภาพจากสิ่งที่เห็นบนจอจริง */
async function numberOnScreen(position) {
  await page.waitForFunction((f) => document.querySelector("canvas").dataset.frame === String(f), position);
  const shot = (await canvas().screenshot()).toString("base64");
  return page.evaluate(async (data) => {
    const image = new Image();
    image.src = `data:image/png;base64,${data}`;
    await image.decode();
    const c = document.createElement("canvas");
    [c.width, c.height] = [image.width, image.height];
    const g = c.getContext("2d");
    g.drawImage(image, 0, 0);
    // object-contain เว้นขอบไว้เมื่อสัดส่วนไม่ตรง
    const scale = Math.min(c.width / 960, c.height / 540);
    const [left, top] = [(c.width - 960 * scale) / 2, (c.height - 540 * scale) / 2];
    let number = 0;
    for (let bit = 0; bit < 16; bit++) {
      const [r] = g.getImageData(left + (bit * 16 + 8) * scale, top + 8 * scale, 1, 1).data;
      if (r > 128) number |= 1 << bit;
    }
    return number;
  }, shot);
}

/** พิกัดจอของเฟรมบน Timeline */
async function xOf(frame) {
  return page.evaluate((f) => {
    const box = document.querySelector("[data-testid=timeline]");
    const clip = box.querySelector("[role=option]");
    const scale = clip ? clip.offsetWidth / (clip.dataset.end - clip.dataset.start) : 3;
    return box.getBoundingClientRect().left - box.scrollLeft + f * scale;
  }, frame);
}
async function drag(from, to, release = true) {
  await page.mouse.move(...from);
  await page.mouse.down();
  await page.mouse.move(...to, { steps: 8 });
  if (release) await page.mouse.up();
}
const rowY = async () => {
  const box = await track("ภาพ 1").boundingBox();
  return box.y + box.height / 2;
};

before(async () => {
  resetWork();
  mkdirSync(media);
  const id = "geq=lum='16+219*mod(floor(N/pow(2,floor(X/32))),2)':cb=128:cr=128";
  execFileSync(ffmpeg, [
    "-v", "error", "-filter_complex",
    `testsrc2=s=1920x1080:r=30:d=6[bg];nullsrc=s=512x32:r=30:d=6,format=yuv420p,${id}[id];` +
      "[bg][id]overlay=0:0:format=yuv420,format=yuv420p[v];aevalsrc='0.002*sin(2*PI*440*t)':s=48000:d=6[a]",
    "-map", "[v]", "-map", "[a]", "-c:v", "libopenh264", "-b:v", "8M", "-g", "250", numbered,
  ]);
  execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", "color=red:s=100x100", "-frames:v", "1", picture]);
  original = [hash(numbered), hash(picture)];
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [numbered, picture]);
  await page.getByText("เพิ่ม 2 ไฟล์").waitFor();
});
after(() => app?.crash());

test("drag a video from the list onto the timeline", async () => {
  const from = await tile("เลขเฟรม").boundingBox();
  await drag([from.x + 30, from.y + 30], [await xOf(2), await rowY()]);
  await waitRanges([[2, 2 + FRAMES]]);
  await waitRanges([[2, 2 + FRAMES]], "เสียง 1");
  await page.keyboard.press("Control+Z");
  await waitRanges([]);
  await tile("เลขเฟรม").dblclick();
  await waitRanges([[0, FRAMES]]);
  assert.equal(await numberOnScreen(0), 0);
});

test("scrubbing and stepping show the exact frame", async () => {
  const ruler = await page.getByTestId("ruler").boundingBox();
  await drag([await xOf(10), ruler.y + 10], [await xOf(100), ruler.y + 10]);
  await page.getByText(timecode(100)).first().waitFor();
  assert.equal(await numberOnScreen(100), 100);
  await page.keyboard.press("ArrowRight");
  assert.equal(await numberOnScreen(101), 101);
  await press("ArrowLeft", 3);
  assert.equal(await numberOnScreen(98), 98);
});

test("cut out the middle; the first and last frames are exact", async () => {
  await page.keyboard.press("Home");
  await press("ArrowRight", 37);
  await page.keyboard.press("s");
  await waitRanges([[0, 37], [37, FRAMES]]);
  await press("ArrowRight", 34);
  await page.keyboard.press("KeyS");
  await waitRanges([[0, 37], [37, 71], [71, FRAMES]]);
  await track("เสียง 1").getByRole("option").nth(1).click();
  assert.equal(await page.locator("[role=option][aria-selected=true]").count(), 2, "sound and picture together");
  await page.keyboard.press("Delete");
  await waitRanges([[0, 37], [71, FRAMES]]);
  await button("เรียงคลิปให้ชิดกัน").click();
  await waitRanges([[0, 37], [37, FRAMES - 34]]);
  await waitRanges([[0, 37], [37, FRAMES - 34]], "เสียง 1");
  await page.keyboard.press("Home");
  await press("ArrowRight", 36);
  assert.equal(await numberOnScreen(36), 36);
  await page.keyboard.press("ArrowRight");
  assert.equal(await numberOnScreen(37), 71);
});

test("trim and reorder with the mouse", async () => {
  await page.keyboard.press("Shift+Z");
  await sleep(100);
  const y = await rowY();
  await page.keyboard.press("End");
  await drag([(await xOf(146)) - 3, y], [(await xOf(126)) - 3, y]);
  // การแก้ส่งไปที่ Rust หลังปล่อยเมาส์ จึงรอผลก่อนอ่าน
  let trimmed = await ranges();
  for (let i = 0; i < 40 && Math.abs(trimmed[1][1] - 126) > 1; i++) {
    await sleep(50);
    trimmed = await ranges();
  }
  assert.ok(Math.abs(trimmed[1][1] - 126) <= 1, JSON.stringify(trimmed));
  await page.waitForFunction(
    (t) => document.querySelector("[data-testid=timecode]").innerText === t, timecode(trimmed[1][1]), { timeout: 500 },
  );
  const length = trimmed[1][1] - 37;
  // ลากคลิปหลังมาไว้หน้าสุด
  await drag([await xOf(80), y], [(await xOf(80)) - (await xOf(37)) + (await xOf(5)), y], false);
  await page.getByTestId("marker").waitFor();
  await page.screenshot({ path: join(work, "drag.png") });
  await page.mouse.up();
  await waitRanges([[0, length], [length, length + 37]]);
  await page.keyboard.press("Control+Z");
  await waitRanges(trimmed);
  // กด Escape ระหว่างลากต้องไม่เปลี่ยนอะไร
  await drag([await xOf(80), y], [await xOf(150), y], false);
  await page.keyboard.press("Escape");
  await page.mouse.up();
  await waitRanges(trimmed);
});

test("pictures can be added and undone back to the start", async () => {
  await tile("ภาพ").click();
  await page.keyboard.press("e");
  await page.waitForFunction(() => document.querySelectorAll("[role=option]").length === 5);
  await press("Control+Z", 20);
  await waitRanges([]);
  await press("Control+Y", 20);
  await page.waitForFunction(() => document.querySelectorAll("[role=option]").length === 5);
});

test("playing follows the clock across the cut and stops at the end", async () => {
  await tile("ภาพ").click();
  await page.keyboard.press("Control+Z");
  await page.keyboard.press("Home");
  // ภาพของตำแหน่งเดิมจาก Ctrl+Z อาจมาถึงจอหลังกด Home จึงรอให้เห็นเฟรม 0 ก่อนเริ่มจับเวลา
  await page.waitForFunction(() => document.querySelector("canvas").dataset.frame === "0");
  const [, [, end]] = await ranges();
  await page.evaluate(() => {
    window.seen = [];
    const c = document.querySelector("canvas");
    window.watch = new MutationObserver(() => window.seen.push([performance.now(), +c.dataset.frame]));
    window.watch.observe(c, { attributes: true, attributeFilter: ["data-frame"] });
  });
  await page.keyboard.press("Space");
  await button("หยุด (Space)").waitFor();
  await sleep(1000);
  await page.screenshot({ path: join(work, "play.png") });
  await button("เล่น").waitFor({ timeout: 15_000 });
  const seen = await page.evaluate(() => (window.watch.disconnect(), window.seen.filter(([, f]) => f > 0)));
  const frames = new Set(seen.map(([, f]) => f));
  const lateness = seen.map(([t, f]) => t - seen[0][0] - ((f - seen[0][1]) * 1000) / 30);
  const spread = Math.round(Math.max(...lateness) - Math.min(...lateness));
  console.log(`${frames.size} of ${end - 1} frames reached the screen, timing spread ${spread} ms`);
  assert.ok(frames.size >= (end - 1) * 0.97);
  assert.ok(spread < 100);
  assert.equal(await page.getByTestId("timecode").innerText(), timecode(end));
});

test("pausing keeps the frame that is on screen", async () => {
  await page.keyboard.press("Space");
  await sleep(1200);
  await page.keyboard.press("Space");
  await button("เล่น").waitFor();
  const frame = Number(await canvas().getAttribute("data-frame"));
  assert.ok(frame > 5, String(frame));
  assert.equal(await page.getByTestId("timecode").innerText(), timecode(frame));
  assert.equal(await numberOnScreen(frame), frame < 37 ? frame : frame + 34);
});

test("used files cannot be removed by accident", async () => {
  await tile("เลขเฟรม").click();
  await page.keyboard.press("Delete");
  await page.getByText("นำออกไม่ได้ เพราะไฟล์นี้ถูกใช้อยู่บน Timeline").waitFor();
  await button("ปิดข้อความ").click();
});

test("fullscreen and back", async () => {
  await button("เต็มจอ").click();
  await page.waitForFunction(() => document.querySelector("canvas").getBoundingClientRect().width > innerWidth * 0.8);
  await page.keyboard.press("Escape");
  await page.waitForFunction(() => document.querySelector("canvas").getBoundingClientRect().width < innerWidth * 0.8);
});

test("the timeline survives save and reopen, and a missing file is explained", async () => {
  const before = await ranges();
  answerDialog(project);
  await page.keyboard.press("Control+S");
  await page.getByText("บันทึกแล้ว").waitFor();
  await button("หน้าแรก").click();
  await page.getByRole("button", { name: /ตัดต่อ/ }).click();
  await waitRanges(before);
  assert.equal(await numberOnScreen(0), 0);
  renameSync(numbered, `${numbered}.moved`);
  await page.keyboard.press("ArrowRight");
  await page.getByText("ไม่พบไฟล์ อาจถูกย้าย ลบ หรือเปลี่ยนชื่อ").waitFor();
  renameSync(`${numbered}.moved`, numbered);
});

test("original files are untouched", () => {
  assert.deepEqual([hash(numbered), hash(picture)], original);
});
