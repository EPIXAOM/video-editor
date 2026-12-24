// แทรก, ทับ, Copy/Paste, Duplicate, Ripple Delete/Trim, เลือกด้วยกรอบ และลากหลายคลิป
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const red = join(work, "แดง.mp4");
const blue = join(work, "น้ำเงิน.mp4");
let app;
let page;

const button = (name) => page.getByRole("button", { name, exact: true });
const tile = (name) => page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button", { hasText: name });
const lane = (name) => page.getByRole("listbox", { name, exact: true });
const ranges = (name) =>
  lane(name).getByRole("option").evaluateAll((all) => all.map((c) => [+c.dataset.start, +c.dataset.end]));
async function waitRanges(name, expected) {
  const wanted = JSON.stringify(expected);
  for (let i = 0; i < 100; i++) {
    if (JSON.stringify(await ranges(name)) === wanted) return;
    await page.waitForTimeout(50);
  }
  assert.deepEqual(await ranges(name), expected, name);
}
/** ภาพและเสียงต้องอยู่ช่วงเดียวกัน */
async function both(expected) {
  await waitRanges("ภาพ 1", expected);
  await waitRanges("เสียง 1", expected);
}
async function playhead(to) {
  await page.keyboard.press("Home");
  for (let i = 0; i < to; i++) await page.keyboard.press("ArrowRight");
  await page.waitForFunction((f) => document.querySelector("section[aria-label='จอภาพ'] canvas").dataset.frame === String(f), to);
}

async function drag(from, to, { ctrl = false } = {}) {
  await page.mouse.move(...from);
  if (ctrl) await page.keyboard.down("Control");
  await page.mouse.down();
  for (let i = 1; i <= 8; i++) {
    await page.mouse.move(from[0] + ((to[0] - from[0]) * i) / 8, from[1] + ((to[1] - from[1]) * i) / 8);
  }
  await page.mouse.up();
  if (ctrl) await page.keyboard.up("Control");
}

/** จุดบน Timeline ที่ตรงกับเฟรมนั้นใน track นั้น */
async function spot(name, frame) {
  const box = await lane(name).boundingBox();
  const x = await page.evaluate((f) => {
    const scroller = document.querySelector("[data-testid=timeline]");
    const clip = scroller.querySelector("[role=option]");
    const scale = clip.offsetWidth / (clip.dataset.end - clip.dataset.start);
    return scroller.getBoundingClientRect().left + (f + 0.3) * scale - scroller.scrollLeft;
  }, frame);
  return [x, box.y + box.height / 2];
}
const clipBox = (name, n) => lane(name).getByRole("option").nth(n).boundingBox();

/** เริ่มจากคลิปแดงสองคลิปต่อกัน */
async function twoReds() {
  await page.keyboard.press("Control+A");
  await page.keyboard.press("Delete");
  await both([]);
  await tile("แดง").dblclick();
  await tile("แดง").dblclick();
  await both([[0, 90], [90, 180]]);
}

before(async () => {
  resetWork();
  const make = (color, output, sound) =>
    execFileSync(ffmpeg, [
      "-v", "error", "-f", "lavfi", "-i", `color=${color}:s=320x180:r=30:d=3`,
      ...(sound ? ["-f", "lavfi", "-i", "sine=f=440:d=3"] : []),
      "-c:v", "libopenh264", "-shortest", output,
    ]);
  make("red", red, true);
  make("blue", blue, false);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [red, blue]);
  await page.getByText("เพิ่ม 2 ไฟล์").waitFor();
  await tile("แดง").dblclick();
  await both([[0, 90]]);
});
after(() => app?.crash());

test("insert pushes everything later, overwrite replaces only its own track", async () => {
  await playhead(30);
  await tile("น้ำเงิน").click();
  await page.keyboard.press(",");
  await waitRanges("ภาพ 1", [[0, 30], [30, 120], [120, 180]]);
  await waitRanges("เสียง 1", [[0, 30], [120, 180]]);
  await page.keyboard.press("Control+Z");
  await both([[0, 90]]);
  await page.keyboard.press(".");
  await waitRanges("ภาพ 1", [[0, 30], [30, 120]]);
  await waitRanges("เสียง 1", [[0, 90]]);
  await page.keyboard.press("Control+Z");
  await both([[0, 90]]);
});

test("copy, paste over and paste in between", async () => {
  const clip = await clipBox("ภาพ 1", 0);
  await page.mouse.click(clip.x + clip.width / 2, clip.y + clip.height / 2);
  await page.keyboard.press("Control+C");
  await page.getByText("คัดลอก 2 คลิป").waitFor();
  await page.keyboard.press("End");
  await page.keyboard.press("Control+V");
  await both([[0, 90], [90, 180]]);
  // Playhead ไปท้ายส่วนที่วาง วางซ้ำจึงต่อกันไปได้
  await page.waitForFunction(() => document.querySelector("section[aria-label='จอภาพ'] canvas").dataset.frame === "180");
  await page.keyboard.press("Control+Z");
  await playhead(45);
  await page.keyboard.press("Control+Shift+V");
  await both([[0, 45], [45, 135], [135, 180]]);
  await page.keyboard.press("Control+Z");
  await both([[0, 90]]);
});

test("duplicate puts a copy right after", async () => {
  const clip = await clipBox("ภาพ 1", 0);
  await page.mouse.click(clip.x + clip.width / 2, clip.y + clip.height / 2);
  await page.keyboard.press("Control+D");
  await both([[0, 90], [90, 180]]);
});

test("ripple delete closes only what is empty on every track", async () => {
  await button("เพิ่ม track ภาพ").click();
  const from = await tile("น้ำเงิน").boundingBox();
  await drag([from.x + 30, from.y + 30], await spot("ภาพ 2", 45));
  await waitRanges("ภาพ 2", [[45, 135]]);
  const clip = await clipBox("ภาพ 1", 0);
  await page.mouse.click(clip.x + clip.width / 2, clip.y + clip.height / 2);
  await page.keyboard.press("Shift+Delete");
  await both([[45, 135]]);
  await waitRanges("ภาพ 2", [[0, 90]]);
  await page.keyboard.press("Control+Z");
  await both([[0, 90], [90, 180]]);
});

test("Q and W trim to the playhead and close the gap", async () => {
  await page.getByRole("group", { name: "หัว ภาพ 2" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: /ลบ track/ }).click();
  await twoReds();
  await playhead(30);
  await page.keyboard.press("q");
  await both([[0, 60], [60, 150]]);
  await page.waitForFunction(() => document.querySelector("section[aria-label='จอภาพ'] canvas").dataset.frame === "0");
  await playhead(40);
  await page.keyboard.press("w");
  await both([[0, 40], [40, 130]]);
});

test("Ctrl+drag an edge ripples the clips after it", async () => {
  const clip = await clipBox("ภาพ 1", 0);
  const [x] = await spot("ภาพ 1", 60);
  await drag([clip.x + clip.width - 2, clip.y + clip.height / 2], [x, clip.y + clip.height / 2], { ctrl: true });
  await both([[0, 60], [60, 150]]);
});

test("a box selects several clips and they move together", async () => {
  const [x0, y] = await spot("ภาพ 1", 200);
  const [x1] = await spot("ภาพ 1", 10);
  await drag([x0, y], [x1, y + 5]);
  assert.equal(await page.locator("[role=option][aria-selected=true]").count(), 4);
  const clip = await clipBox("ภาพ 1", 0);
  const [to] = await spot("ภาพ 1", 30);
  await drag([clip.x + 20, clip.y + 10], [to + 20, clip.y + 10]);
  await both([[30, 90], [90, 180]]);
  await page.keyboard.press("Control+Z");
  await both([[0, 60], [60, 150]]);
});
