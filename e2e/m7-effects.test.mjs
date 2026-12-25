// M7: Effect ในแผงรายละเอียด ลำดับของ Effect ความแรง 0 และการปิด Effect
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, clipTab, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const halves = join(work, "สองสี.mp4");
let app;
let page;

const button = (name) => page.getByRole("button", { name, exact: true });
const tile = (name) => page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button", { hasText: name });
const lane = (name) => page.getByRole("listbox", { name, exact: true });
const field = (name) => page.getByLabel(name, { exact: true });
const card = (name) => page.getByRole("listitem", { name: `Effect ${name}`, exact: true });
const cards = () => page.locator("section[aria-label='เอฟเฟกต์'] li").evaluateAll((all) => all.map((li) => li.getAttribute("aria-label")));

async function waitFor(check, what) {
  for (let i = 0; i < 100; i++) {
    if (await check()) return;
    await page.waitForTimeout(50);
  }
  assert.fail(what);
}
async function setField(name, value) {
  await field(name).fill(String(value));
  await field(name).press("Enter");
  await waitFor(async () => Number(await field(name).inputValue()) === value, `${name} = ${value}`);
}
const W = 320;
const H = 180;
/** ส่งออกภาพที่ Playhead ด้วยค่าล่าสุดใน Rust แล้วคืนพิกเซล RGB ของภาพที่ย่อเหลือ 320x180 */
let shots = 0;
async function exported() {
  const path = join(work, `ภาพ ${++shots}.png`);
  answerDialog(path);
  await page.evaluate(() => document.activeElement?.blur());
  await page.keyboard.press("Control+Shift+E");
  await page.getByText(`บันทึกภาพแล้วที่ ${path}`).waitFor();
  return execFileSync(ffmpeg, ["-v", "error", "-i", path, "-vf", `scale=${W}:${H}`, "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"]);
}
const pixel = (rgb, x, y) => [...rgb.subarray((y * W + x) * 3, (y * W + x) * 3 + 3)];
const meanDiff = (a, b) => a.reduce((sum, v, i) => sum + Math.abs(v - b[i]), 0) / a.length;

let plain;

before(async () => {
  resetWork();
  execFileSync(ffmpeg, [
    "-v", "error", "-f", "lavfi", "-i", "color=c=0xC03030:s=1280x720:r=30:d=2,drawbox=x=640:y=0:w=640:h=720:color=0x3030C0:t=fill",
    "-c:v", "libopenh264", "-b:v", "6M", halves,
  ]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [halves]);
  await page.getByText("เพิ่ม 1 ไฟล์").waitFor();
  await tile("สองสี").dblclick();
  await lane("ภาพ 1").getByRole("option").first().waitFor();
  await page.locator("[data-testid=timeline]").click({ position: { x: 5, y: 5 } }).catch(() => {});
  await page.keyboard.press("Home");
  await lane("ภาพ 1").getByRole("option").first().click({ position: { x: 40, y: 10 } });
  await clipTab(page, "เอฟเฟกต์");
  await page.locator("section[aria-label='เอฟเฟกต์']").waitFor();
  plain = await exported();
});
after(() => app?.crash());

test("blur picked from the menu softens the edge between the colours", async () => {
  await page.getByLabel("เพิ่ม Effect", { exact: true }).selectOption("blur");
  await card("เบลอ").waitFor();
  await setField("รัศมีของเบลอ (px)", 40);
  const blurred = await exported();
  const edge = pixel(blurred, W / 2 - 2, 90);
  // ที่ขอบ สีแดงและน้ำเงินผสมกัน ไกลจากขอบยังเป็นสีเดิม (สีกลาง ๆ เพื่อให้ความคมเกินขอบได้โดยไม่ชนขีดสุดของสี)
  assert.ok(edge[0] < 170 && edge[2] > 70, `edge ${edge}`);
  assert.ok(pixel(blurred, 20, 90)[0] > 175, `left ${pixel(blurred, 20, 90)}`);
  assert.ok(meanDiff(blurred, plain) > 1, "picture changed");
});

test("intensity 0 and switching the effect off both give the original picture", async () => {
  await setField("ความแรงของเบลอ (%)", 0);
  const zero = await exported();
  await setField("ความแรงของเบลอ (%)", 100);
  await page.getByLabel("เปิดใช้เบลอ", { exact: true }).click();
  await waitFor(async () => !(await page.getByLabel("เปิดใช้เบลอ", { exact: true }).isChecked()), "blur off");
  const off = await exported();
  const toZero = meanDiff(zero, plain);
  const toOff = meanDiff(off, plain);
  console.log(`mean difference from no effect: intensity 0 → ${toZero.toFixed(3)}, off → ${toOff.toFixed(3)}`);
  assert.ok(toZero < 0.01 && toOff < 0.01);
  assert.deepEqual(zero, off);
  await page.getByLabel("เปิดใช้เบลอ", { exact: true }).click();
  await waitFor(() => page.getByLabel("เปิดใช้เบลอ", { exact: true }).isChecked(), "blur on");
});

test("swapping blur and sharpen gives a different picture", async () => {
  await setField("รัศมีของเบลอ (px)", 6);
  await page.getByLabel("เพิ่ม Effect", { exact: true }).selectOption("sharpen");
  await card("เพิ่มความคม").waitFor();
  await setField("ความคมของเพิ่มความคม (%)", 300);
  await setField("รัศมีของเพิ่มความคม (px)", 20);
  const blurFirst = await exported();
  await button("ย้ายเพิ่มความคมขึ้น").click();
  await waitFor(async () => (await cards())[0] === "Effect เพิ่มความคม", "sharpen moved up");
  const sharpenFirst = await exported();
  // ภาพมีขอบสีเดียว ความต่างจึงอยู่ที่แถบรอบขอบ
  const band = (rgb) => [...Array(H).keys()].flatMap((y) => [...Array(32).keys()].flatMap((i) => pixel(rgb, W / 2 - 16 + i, y)));
  const [one, two] = [band(blurFirst), band(sharpenFirst)];
  const d = meanDiff(one, two);
  const most = one.reduce((m, v, i) => Math.max(m, Math.abs(v - two[i])), 0);
  console.log(`blur→sharpen vs sharpen→blur near the edge: mean difference ${d.toFixed(2)}, largest ${most}`);
  // ความคมก่อนเบลอ: ขอบนุ่ม เบลอก่อนความคม: มีขอบสว่างและมืดรอบรอยต่อ
  assert.ok(d > 0.5 && most >= 20, `${d} ${most}`);
  // ย้อนกลับได้ทีละขั้น
  await page.evaluate(() => document.activeElement?.blur());
  await page.keyboard.press("Control+Z");
  await waitFor(async () => (await cards())[0] === "Effect เบลอ", "undo puts blur first");
  assert.ok(meanDiff(await exported(), blurFirst) < 0.05);
});

test("an effect is removed and the removal undoes", async () => {
  await button("ลบเพิ่มความคม").click();
  await waitFor(async () => (await cards()).length === 1, "one card left");
  await page.evaluate(() => document.activeElement?.blur());
  await page.keyboard.press("Control+Z");
  await waitFor(async () => (await cards()).length === 2, "card back");
  // Keyframe ของ Effect แสดงบนคลิปใน Timeline
  await button("Keyframe ของรัศมีของเบลอ").click();
  await lane("ภาพ 1").locator("[data-keyframe]").first().waitFor();
});
