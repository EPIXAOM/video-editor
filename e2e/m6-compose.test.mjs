// M6: ซ้อนหลาย track, ค่าภาพใน Inspector, ลากกรอบบนจอภาพ และ Keyframe
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const red = join(work, "แดง.mp4");
const blue = join(work, "น้ำเงิน 4x3.mp4");
let app;
let page;

const button = (name) => page.getByRole("button", { name, exact: true });
const tile = (name) => page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button", { hasText: name });
const lane = (name) => page.getByRole("listbox", { name, exact: true });
const header = (name) => page.getByRole("group", { name: `หัว ${name}`, exact: true });
const field = (name) => page.getByLabel(name, { exact: true });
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
async function waitValue(name, check) {
  for (let i = 0; i < 100; i++) {
    if (check(Number(await field(name).inputValue()))) return Number(await field(name).inputValue());
    await page.waitForTimeout(50);
  }
  assert.fail(`${name} = ${await field(name).inputValue()}`);
}
async function drag(from, to, steps = 10) {
  await page.mouse.move(...from);
  await page.mouse.down();
  for (let i = 1; i <= steps; i++) {
    await page.mouse.move(from[0] + ((to[0] - from[0]) * i) / steps, from[1] + ((to[1] - from[1]) * i) / steps);
  }
  await page.mouse.up();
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
async function playhead(to) {
  await page.locator("[data-testid=timeline]").click({ position: { x: 5, y: 5 } }).catch(() => {});
  await page.keyboard.press("Home");
  for (let i = 0; i < to; i++) await page.keyboard.press("ArrowRight");
  await page.waitForFunction((f) => document.querySelector("section[aria-label='จอภาพ'] canvas").dataset.frame === String(f), to);
}
/** ส่งออกภาพที่ Playhead แล้วคืนสี RGB ที่จุด (x, y) ของภาพที่ย่อเหลือ 128x72 */
async function exported(name) {
  const path = join(work, name);
  answerDialog(path);
  // ช่องที่กำลังพิมพ์รับปุ่มเองทั้งหมด คีย์ลัดจึงต้องกดนอกช่อง
  await page.evaluate(() => document.activeElement?.blur());
  await page.keyboard.press("Control+Shift+E");
  await page.getByText(`บันทึกภาพแล้วที่ ${path}`).waitFor();
  const rgb = execFileSync(ffmpeg, ["-v", "error", "-i", path, "-vf", "scale=128:72", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"]);
  return (x, y) => [...rgb.subarray((y * 128 + x) * 3, (y * 128 + x) * 3 + 3)];
}
const near = (got, want, tolerance = 12) => got.every((v, i) => Math.abs(v - want[i]) <= tolerance);

before(async () => {
  resetWork();
  const make = (graph, path) =>
    execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", graph, "-c:v", "libopenh264", "-b:v", "4M", path]);
  make("color=c=red:s=1280x720:r=30:d=3", red);
  make("color=c=blue:s=640x480:r=30:d=3", blue);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [red, blue]);
  await page.getByText("เพิ่ม 2 ไฟล์").waitFor();
  await tile("แดง").dblclick();
  await waitRanges("ภาพ 1", [[0, 90]]);
  await button("เพิ่ม track ภาพ").click();
  await header("ภาพ 2").waitFor();
  const from = await tile("น้ำเงิน").boundingBox();
  await drag([from.x + 30, from.y + 30], await spot("ภาพ 2", 0), 8);
  await waitRanges("ภาพ 2", [[0, 90]]);
});
after(() => app?.crash());

test("a 4:3 picture on top shows the lower track in its side bars", async () => {
  await playhead(0);
  const at = await exported("แถบข้าง.png");
  assert.ok(near(at(4, 36), [255, 0, 0]), String(at(4, 36)));
  assert.ok(near(at(64, 36), [0, 0, 255]), String(at(64, 36)));
});

test("scale and opacity typed in the Inspector change the picture", async () => {
  await lane("ภาพ 2").getByRole("option").first().click({ position: { x: 40, y: 10 } });
  await field("ขนาด (%)").fill("50");
  await field("ขนาด (%)").press("Enter");
  await field("ความทึบ (%)").fill("50");
  await field("ความทึบ (%)").press("Enter");
  await waitValue("ความทึบ (%)", (v) => v === 50);
  const at = await exported("ย่อและจาง.png");
  // กล่อง 4:3 ย่อครึ่ง กว้าง 37.5% ของจอ ด้านนอกเป็นสีแดง
  assert.ok(near(at(30, 36), [255, 0, 0]), String(at(30, 36)));
  assert.ok(near(at(64, 36), [128, 0, 128], 20), String(at(64, 36)));
});

test("dragging the box on the Monitor moves the picture and undoes in one step", async () => {
  const box = await page.locator("[data-testid=transform-box] polygon").boundingBox();
  const centre = [box.x + box.width / 2, box.y + box.height / 2];
  await drag(centre, [centre[0] + 120, centre[1] + 40], 15);
  const x = await waitValue("แนวนอน (px)", (v) => v > 100);
  assert.ok((await waitValue("แนวตั้ง (px)", (v) => v > 20)) > 20);
  console.log(`dragged 120 screen px → x ${x} project px`);
  await page.locator("[data-testid=timeline]").click({ position: { x: 5, y: 5 } }).catch(() => {});
  await page.keyboard.press("Control+Z");
  await lane("ภาพ 2").getByRole("option").first().click({ position: { x: 40, y: 10 } });
  await waitValue("แนวนอน (px)", (v) => v === 0);
  // ขั้นก่อนหน้า (ความทึบ) ยังอยู่ แปลว่าการลากเป็นขั้นเดียว
  assert.equal(Number(await field("ความทึบ (%)").inputValue()), 50);
});

test("the rotate handle with Shift turns in 15 degree steps", async () => {
  const knob = await page.locator("[data-testid=transform-box] [data-handle=rotate]").boundingBox();
  const box = await page.locator("[data-testid=transform-box] polygon").boundingBox();
  const centre = [box.x + box.width / 2, box.y + box.height / 2];
  const from = [knob.x + knob.width / 2, knob.y + knob.height / 2];
  const radius = centre[1] - from[1];
  await page.keyboard.down("Shift");
  // หมุนไปทางขวาประมาณ 40 องศา
  const to = [centre[0] + radius * Math.sin(0.7), centre[1] - radius * Math.cos(0.7)];
  await drag(from, to, 12);
  await page.keyboard.up("Shift");
  const rotation = await waitValue("หมุน (°)", (v) => v !== 0);
  assert.equal(rotation % 15, 0, String(rotation));
  assert.ok(rotation >= 30 && rotation <= 45, String(rotation));
  await button("คืนค่าเริ่มต้นของหมุน").click();
  await waitValue("หมุน (°)", (v) => v === 0);
});

test("opacity keyframes fade, show on the clip and change curve", async () => {
  await playhead(0);
  await lane("ภาพ 2").getByRole("option").first().click({ position: { x: 40, y: 10 } });
  await field("ความทึบ (%)").fill("100");
  await field("ความทึบ (%)").press("Enter");
  await waitValue("ความทึบ (%)", (v) => v === 100);
  await button("Keyframe ของความทึบ").click();
  await page.locator("button[aria-label='Keyframe ของความทึบ'][aria-pressed=true]").waitFor();
  await playhead(30);
  await lane("ภาพ 2").getByRole("option").first().click({ position: { x: 40, y: 10 } });
  await field("ความทึบ (%)").fill("0");
  await field("ความทึบ (%)").press("Enter");
  await page.locator("button[aria-label='Keyframe ของความทึบ'][aria-pressed=true]").waitFor();
  assert.equal(await lane("ภาพ 2").locator("[data-keyframe]").count(), 2);

  await playhead(15);
  await lane("ภาพ 2").getByRole("option").first().click({ position: { x: 40, y: 10 } });
  assert.equal(await waitValue("ความทึบ (%)", (v) => v === 50), 50);
  const at = await exported("จางครึ่งทาง.png");
  // ทึบ 50% ทับสีแดง ตรงกลางเป็นม่วง
  assert.ok(near(at(64, 36), [128, 0, 128], 20), String(at(64, 36)));

  // ค้างค่าจนถึง Keyframe ถัดไป
  await playhead(0);
  await lane("ภาพ 2").getByRole("option").first().click({ position: { x: 40, y: 10 } });
  await page.getByLabel("การเปลี่ยนค่าระหว่าง Keyframe").selectOption("hold");
  await playhead(15);
  await lane("ภาพ 2").getByRole("option").first().click({ position: { x: 40, y: 10 } });
  assert.equal(await waitValue("ความทึบ (%)", (v) => v === 100), 100);

  // คลิกเครื่องหมาย Keyframe ไปที่ตำแหน่งนั้น
  await lane("ภาพ 2").locator("[data-keyframe='30']").click();
  await page.waitForFunction(() => document.querySelector("section[aria-label='จอภาพ'] canvas").dataset.frame === "30");
});
