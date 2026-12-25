// M8: หน้า Color ในโปรแกรมจริง: แถบเลื่อน วงล้อ เส้นโค้ง เทียบก่อน/หลัง Preset รีเซ็ต และเวลาตอบสนอง
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const preset = join(work, "อบอุ่น.vefx");
let app;
let page;
const button = (name) => page.getByRole("button", { name, exact: true });
const tab = (name) => page.getByRole("tab", { name, exact: true });
const radio = (name) => page.getByRole("radio", { name, exact: true });
const field = (name) => page.getByLabel(name, { exact: true });
const clips = () => page.getByRole("listbox", { name: "ภาพ 1", exact: true }).getByRole("option");
const panel = () => page.locator("aside[aria-label='ปรับสี']");
const value = async (name) => Number(await field(name).inputValue());

async function waitFor(check, what) {
  for (let i = 0; i < 100; i++) {
    if (await check()) return;
    await page.waitForTimeout(50);
  }
  await shot(`fail-${what}`);
  assert.fail(what);
}
const reads = (name, wanted) => waitFor(async () => (await value(name)) === wanted, `${name} = ${wanted}`);
async function type(name, v) {
  await field(name).fill(String(v));
  await field(name).press("Enter");
  await reads(name, v);
}
const blur = () => page.evaluate(() => document.activeElement?.blur());
async function undo() {
  await blur();
  await page.keyboard.press("Control+Z");
}
async function drag(from, to, steps = 10) {
  await page.mouse.move(...from);
  await page.mouse.down();
  for (let i = 1; i <= steps; i++) {
    await page.mouse.move(from[0] + ((to[0] - from[0]) * i) / steps, from[1] + ((to[1] - from[1]) * i) / steps);
  }
  await page.mouse.up();
}
/** สีบนจอภาพจริง ณ สัดส่วน (x, y) ของภาพ 16:9 ที่จัดกลางจอ */
async function screen(x, y = 0.5) {
  const box = await page.locator("section[aria-label='จอภาพ'] canvas").boundingBox();
  const scale = Math.min(box.width / 16, box.height / 9);
  const [w, h] = [16 * scale, 9 * scale];
  const clip = { x: box.x + (box.width - w) / 2 + x * w - 1, y: box.y + (box.height - h) / 2 + y * h - 1, width: 3, height: 3 };
  const png = await page.screenshot({ clip });
  const rgb = execFileSync(ffmpeg, ["-v", "error", "-f", "png_pipe", "-i", "pipe:0", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"], { input: png });
  const middle = Math.floor(rgb.length / 6) * 3;
  return [...rgb.subarray(middle, middle + 3)];
}
const near = (a, b, by = 6) => a.every((v, i) => Math.abs(v - b[i]) <= by);
const shows = (x, check, what) => waitFor(async () => check(await screen(x)), what);
const GRAY = [128, 128, 128];

before(async () => {
  resetWork();
  const path = join(work, "เทา.mp4");
  execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", "color=c=0x808080:s=1920x1080:r=30:d=3", "-vf", "scale=out_color_matrix=bt709",
    "-colorspace", "bt709", "-pix_fmt", "yuv420p", "-c:v", "libopenh264", "-b:v", "8M", path]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [path]);
  await page.getByText("เพิ่ม 1 ไฟล์").waitFor();
  for (const n of [1, 2]) {
    await page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button").first().dblclick();
    await waitFor(async () => (await clips().count()) === n, `clip ${n}`);
  }
  await blur();
  await page.keyboard.press("Shift+KeyZ");
  await page.keyboard.press("Home");
  await page.keyboard.press("Control+Digit4");
  await panel().waitFor();
});
after(() => app?.crash());
const shot = (name) => process.env.VE_SHOTS && page.screenshot({ path: join(process.env.VE_SHOTS, `${name}.png`) });

test("a slider changes the picture, and one drag is one undo", async () => {
  await shows(0.5, (c) => near(c, GRAY), "plain grey first");
  await field("แถบเลื่อนอุณหภูมิสี").scrollIntoViewIfNeeded();
  const track = await field("แถบเลื่อนอุณหภูมิสี").boundingBox();
  const y = track.y + track.height / 2;
  await drag([track.x + track.width / 2, y], [track.x + track.width * 0.9, y]);
  await waitFor(async () => (await value("อุณหภูมิสี")) > 60, "temperature follows the slider");
  await shows(0.5, (c) => c[0] > c[2] + 30, "warm");
  // แถบเลื่อนยังได้รับโฟกัสอยู่ คีย์ลัดต้องใช้ได้
  await page.keyboard.press("Control+Z");
  await reads("อุณหภูมิสี", 0);
  // ลูกศรบนแถบเลื่อนปรับค่า ไม่ใช่เลื่อน Playhead
  await field("แถบเลื่อนอุณหภูมิสี").focus();
  await page.keyboard.press("ArrowRight");
  await reads("อุณหภูมิสี", 1);
  assert.equal(await page.getByTestId("timecode").textContent(), "00:00:00:00");
  await page.keyboard.press("Control+Z");
  await reads("อุณหภูมิสี", 0);
  await shows(0.5, (c) => near(c, GRAY), "grey again after one undo");
  assert.ok(await button("รีเซ็ตสีทั้งหมด").isDisabled(), "the whole node is gone");
});

test("wheels push the picture toward their colour", async () => {
  await tab("วงล้อ").click();
  const disc = page.locator("[data-wheel=gamma]");
  const box = await disc.boundingBox();
  const middle = [box.x + box.width / 2, box.y + box.height / 2];
  await drag(middle, [middle[0] + box.width * 0.7, middle[1]]);
  await shows(0.5, (c) => c[0] > c[1] + 25 && c[0] > c[2] + 25, "red to the right");
  await shot("wheels");
  await disc.dblclick();
  await shows(0.5, (c) => near(c, GRAY), "double click restores the colour");
  await disc.focus();
  for (let i = 0; i < 4; i++) await page.keyboard.press("Shift+ArrowLeft");
  await shows(0.5, (c) => c[0] < c[1] - 10, "arrow keys work too");
  await button("รีเซ็ต วงล้อสี").click();
  await shows(0.5, (c) => near(c, GRAY), "section reset");
});

test("curve points are added, moved, removed and reset", async () => {
  await tab("เส้นโค้ง").click();
  const curve = page.locator("[data-curve=master]");
  const points = () => curve.locator("circle").count();
  const box = await curve.boundingBox();
  const at = (x, y) => [box.x + box.width * x, box.y + box.height * (1 - y)];
  await drag(at(0.5, 0.5), at(0.5, 0.8));
  await waitFor(async () => (await points()) === 3, "a point");
  await shows(0.5, (c) => c[0] > 190 && near(c, [c[0], c[0], c[0]], 4), "brighter grey");
  await page.waitForTimeout(800);
  await shot("curves");
  await page.mouse.dblclick(...at(0.5, 0.8));
  await waitFor(async () => (await points()) === 2, "point removed");
  await shows(0.5, (c) => near(c, GRAY), "back to grey");
  await radio("น้ำเงิน").click();
  await drag(at(0.5, 0.5), at(0.5, 0.2));
  await shows(0.5, (c) => c[2] < c[0] - 40, "less blue");
  await button("รีเซ็ต เส้นโค้ง RGB").click();
  await shows(0.5, (c) => near(c, GRAY), "curves reset");
});

test("compare shows before and after on the monitor only", async () => {
  await tab("พื้นฐาน").click();
  await type("การรับแสง (EV)", 1);
  await shows(0.5, (c) => c[0] > 160, "exposed");
  await radio("แบ่งจอ").click();
  await shows(0.25, (c) => near(c, GRAY), "left is before");
  await shows(0.75, (c) => c[0] > 160, "right is after");
  await shot("compare");
  const line = await page.locator("[data-split]").boundingBox();
  const middle = [line.x + line.width / 2, line.y + line.height / 2];
  const width = (await page.locator("section[aria-label='จอภาพ'] canvas").boundingBox()).width;
  await drag(middle, [middle[0] - width * 0.2, middle[1]]);
  await shows(0.42, (c) => c[0] > 160, "the line moved");
  // ภาพที่บันทึกออกไปต้องไม่มีเส้นแบ่ง
  const png = join(work, "เฟรม.png");
  answerDialog(png);
  await blur();
  await page.keyboard.press("Control+Shift+E");
  await page.getByText(`บันทึกภาพแล้วที่ ${png}`).waitFor();
  const rgb = execFileSync(ffmpeg, ["-v", "error", "-i", png, "-vf", "scale=16:9", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"]);
  assert.ok(rgb[4 * 16 * 3] > 160 && rgb[4 * 16 * 3 + 45] > 160, "graded everywhere");
  await radio("ก่อนปรับ").click();
  await shows(0.9, (c) => near(c, GRAY), "all before");
  // ออกจากหน้า Color แล้วเห็นภาพจริงเสมอ
  await page.keyboard.press("Control+Digit1");
  await shows(0.2, (c) => c[0] > 160, "real picture outside the page");
  await page.keyboard.press("Control+Digit4");
  assert.equal(await radio("หลังปรับ").getAttribute("aria-checked"), "true");
});

test("keyframes, enabling and reset", async () => {
  await button("Keyframe ของการรับแสง").click();
  await waitFor(async () => (await button("Keyframe ของการรับแสง").getAttribute("aria-pressed")) === "true", "key");
  await blur();
  for (let i = 0; i < 10; i++) await page.keyboard.press("ArrowRight");
  await type("การรับแสง (EV)", -1);
  await blur();
  for (let i = 0; i < 5; i++) await page.keyboard.press("ArrowLeft");
  await reads("การรับแสง (EV)", 0);
  await page.keyboard.press("Home");
  await reads("การรับแสง (EV)", 1);
  await field("เปิดใช้สี").click();
  await shows(0.5, (c) => near(c, GRAY), "off");
  await field("เปิดใช้สี").click();
  await shows(0.5, (c) => c[0] > 160, "on");
  await button("รีเซ็ตสีทั้งหมด").click();
  await shows(0.5, (c) => near(c, GRAY), "reset");
  assert.equal(await value("การรับแสง (EV)"), 0);
  await undo();
  await reads("การรับแสง (EV)", 1);
});

test("a colour preset replaces only the colour of the chosen clips", async () => {
  await type("อุณหภูมิสี", 50);
  await tab("Preset").click();
  await button("บันทึกจากคลิปนี้").click();
  await page.getByLabel("ชื่อ Preset", { exact: true }).fill("อบอุ่น");
  await button("บันทึก Preset").click();
  await button("ใช้ Preset อบอุ่น").waitFor();
  answerDialog(preset);
  await button("ส่งออก Preset อบอุ่น").click();
  await page.getByText(`ส่งออก Preset แล้วที่ ${preset}`).waitFor();
  const saved = JSON.parse(readFileSync(preset, "utf8")).effects;
  assert.deepEqual(saved.map((e) => e.kind), ["grade"]);
  await button("ลบ Preset อบอุ่น").click();
  await button("ลบ Preset นี้").click();
  await button("ใช้ Preset อบอุ่น").waitFor({ state: "detached" });
  answerDialog(preset);
  await button("นำเข้าไฟล์").click();
  await button("ใช้ Preset อบอุ่น").waitFor();

  // คลิปที่สองมีเบลออยู่ก่อน Effect อื่นต้องคงเดิม
  await page.keyboard.press("Control+Digit3");
  await page.getByRole("tab", { name: "Timeline", exact: true }).click();
  await clips().nth(1).click({ position: { x: 60, y: 40 } });
  await button("ใส่ เบลอ").click();
  const cards = () => page.locator("section[aria-label='เอฟเฟกต์'] li").evaluateAll((all) => all.map((li) => li.getAttribute("aria-label")).join());
  await waitFor(async () => (await cards()) === "Effect เบลอ", "blur");
  await page.keyboard.press("Control+Digit4");
  await page.getByText("Playhead ไม่อยู่บนคลิปนี้").waitFor();
  await button("ไปที่คลิป").click();
  await button("ใช้ Preset อบอุ่น").click();
  await shows(0.5, (c) => c[0] > c[2] + 20, "warm second clip");
  await page.keyboard.press("Control+Digit3");
  await waitFor(async () => (await cards()) === "Effect Color,Effect เบลอ", "colour first, blur kept");
  await button("ปรับในหน้า Color").click();
  await panel().waitFor();
  await tab("พื้นฐาน").click();
  await reads("อุณหภูมิสี", 50);
});

/** เกณฑ์ของ M8: ปรับแล้วเห็นผลใน Preview ไม่เกิน 100 ms ด้วยภาพ 1080p และหลายเครื่องมือพร้อมกัน */
test("a change reaches the monitor within 100 ms", async () => {
  await type("ความต่างสี", 30);
  await type("ส่วนมืด", 40);
  await type("ส่วนสว่าง", -40);
  await tab("เส้นโค้ง").click();
  const box = await page.locator("[data-curve=master]").boundingBox();
  await drag([box.x + box.width / 2, box.y + box.height / 2], [box.x + box.width / 2, box.y + box.height * 0.4]);
  await tab("พื้นฐาน").click();
  await field("คุณภาพ Preview").selectOption("full");
  // ภาพใหญ่ขึ้นแล้วต้องยังเต็มจอ ไม่ใช่อยู่แค่มุมหนึ่ง
  await waitFor(async () => (await screen(0.95, 0.05)).every((v) => v > 60) && (await screen(0.05, 0.95)).every((v) => v > 60), "fills the monitor");
  for (const name of ["ตามสี", "สมดุล/ขอบ", "Preset", "พื้นฐาน"]) {
    await tab(name).click();
    await shot(name.replace("/", "-"));
  }
  await page.waitForTimeout(500);
  const result = await page.evaluate(async () => {
    const canvas = document.querySelector("section[aria-label='จอภาพ'] canvas");
    const slider = document.querySelector("[aria-label='แถบเลื่อนการรับแสง']");
    const setValue = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set;
    const times = [];
    for (let i = 0; i < 40; i++) {
      const drawn = new Promise((done) => {
        const watch = new MutationObserver(() => (watch.disconnect(), done(performance.now())));
        watch.observe(canvas, { attributeFilter: ["data-frame"] });
      });
      const start = performance.now();
      setValue.call(slider, String(-1 + i * 0.05));
      slider.dispatchEvent(new Event("input", { bubbles: true }));
      times.push((await drawn) - start);
      await new Promise((r) => setTimeout(r, 30));
    }
    slider.dispatchEvent(new KeyboardEvent("keyup", { bubbles: true }));
    times.sort((a, b) => a - b);
    return { median: times[20], worst: times[39], width: canvas.width };
  });
  console.log(`change to picture at ${result.width} px wide: median ${result.median.toFixed(0)} ms, worst ${result.worst.toFixed(0)} ms`);
  assert.ok(result.worst <= 100, JSON.stringify(result));
});
