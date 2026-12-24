// Freeze Frame ทั้งสามคำสั่ง กับวิดีโอที่ฝังหมายเลขเฟรมไว้ในภาพ
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const numbered = join(work, "หมายเลข.mp4");
const saved = join(work, "เฟรม.png");
let app;
let page;

const button = (name) => page.getByRole("button", { name, exact: true });
const files = () => page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button");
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
async function playhead(to) {
  await page.keyboard.press("Home");
  for (let i = 0; i < to; i++) await page.keyboard.press("ArrowRight");
  await page.waitForFunction((f) => document.querySelector("section[aria-label='จอภาพ'] canvas").dataset.frame === String(f), to);
}

/** ช่องละ 32 พิกเซลจากซ้าย ขาวคือ 1 ช่องซ้ายสุดคือบิตต่ำสุด */
function frameNumber(png) {
  const gray = execFileSync(ffmpeg, ["-v", "error", "-i", png, "-vf", "scale=1280:720", "-f", "rawvideo", "-pix_fmt", "gray", "pipe:1"]);
  let n = 0;
  for (let bit = 0; bit < 12; bit++) if (gray[16 * 1280 + bit * 32 + 16] > 128) n |= 1 << bit;
  return n;
}

before(async () => {
  resetWork();
  execFileSync(ffmpeg, [
    "-v", "error", "-f", "lavfi", "-i",
    "nullsrc=s=1280x720:r=30:d=4,format=yuv420p,geq=lum='16+219*mod(floor(N/pow(2,floor(X/32))),2)':cb=128:cr=128",
    "-f", "lavfi", "-i", "sine=f=440:d=4", "-c:v", "libopenh264", "-b:v", "8M", "-g", "60", "-shortest", numbered,
  ]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [numbered]);
  await page.getByText("เพิ่ม 1 ไฟล์").waitFor();
  await files().first().dblclick();
  await waitRanges("ภาพ 1", [[0, 120]]);
});
after(() => app?.crash());

test("the exported frame is the frame on the Monitor", async () => {
  await playhead(47);
  answerDialog(saved);
  await page.keyboard.press("Control+Shift+E");
  await page.getByText("บันทึกภาพแล้วที่").waitFor();
  assert.ok(existsSync(saved));
  assert.equal(frameNumber(saved), 47);
});

test("creating a freeze frame adds a picture without touching the timeline", async () => {
  await page.keyboard.press("Control+Shift+F");
  await page.getByText("เพิ่มภาพนิ่งในไฟล์ของโปรเจกต์แล้ว").waitFor();
  await assert.doesNotReject(files().nth(1).waitFor());
  assert.match(await files().nth(1).innerText(), /ภาพนิ่ง 00-00-01-17/);
  await waitRanges("ภาพ 1", [[0, 120]]);
  await page.keyboard.press("Control+Z");
  await page.waitForFunction(() => document.querySelectorAll("section[aria-label='ไฟล์ในโปรเจกต์'] li button").length === 1);
});

test("inserting a freeze frame splits the clip, pushes the rest and undoes in one step", async () => {
  await page.keyboard.press("Shift+F");
  await page.getByText("แทรกภาพนิ่งแล้ว").waitFor();
  // ภาพนิ่ง 2 วินาทีตามค่าเริ่มต้น เสียงเว้นว่างไว้ตรงภาพนิ่ง ส่วนหลังยังตรงกัน
  await waitRanges("ภาพ 1", [[0, 47], [47, 107], [107, 180]]);
  await waitRanges("เสียง 1", [[0, 47], [107, 180]]);
  // กลางภาพนิ่งยังเป็นภาพของเฟรม 47 และหลังภาพนิ่งคือเฟรม 47 ของไฟล์ต่อ
  const middle = join(work, "กลาง.png");
  const later = join(work, "หลัง.png");
  await playhead(80);
  answerDialog(middle);
  await page.keyboard.press("Control+Shift+E");
  await page.getByText(`บันทึกภาพแล้วที่ ${middle}`).waitFor();
  assert.equal(frameNumber(middle), 47);
  await page.keyboard.press("End");
  for (let i = 0; i < 73; i++) await page.keyboard.press("ArrowLeft");
  answerDialog(later);
  await page.keyboard.press("Control+Shift+E");
  await page.getByText(`บันทึกภาพแล้วที่ ${later}`).waitFor();
  assert.equal(frameNumber(later), 47);

  // ปรับความยาวด้วยการลากขอบท้ายเข้ามา 1 วินาที
  const clip = lane("ภาพ 1").getByRole("option").nth(1);
  const box = await clip.boundingBox();
  const perFrame = box.width / 60;
  await page.mouse.move(box.x + box.width - 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width - 2 - 30 * perFrame, box.y + box.height / 2, { steps: 8 });
  await page.mouse.up();
  await waitRanges("ภาพ 1", [[0, 47], [47, 77], [107, 180]]);

  await page.keyboard.press("Control+Z");
  await waitRanges("ภาพ 1", [[0, 47], [47, 107], [107, 180]]);
  await page.keyboard.press("Control+Z");
  await waitRanges("ภาพ 1", [[0, 120]]);
  await waitRanges("เสียง 1", [[0, 120]]);
  await page.waitForFunction(() => document.querySelectorAll("section[aria-label='ไฟล์ในโปรเจกต์'] li button").length === 1);
});

test("the length of inserted freeze frames can be set in preferences", async () => {
  await page.keyboard.press("Control+Comma");
  const dialog = page.getByRole("dialog");
  await dialog.getByLabel("ความยาวภาพนิ่งจาก Freeze Frame").selectOption("1");
  await dialog.getByRole("button", { name: "เสร็จ" }).click();
  await playhead(30);
  await page.keyboard.press("Shift+F");
  await waitRanges("ภาพ 1", [[0, 30], [30, 60], [60, 150]]);
  await page.keyboard.press("Control+Z");
  await waitRanges("ภาพ 1", [[0, 120]]);
});

test("freeze frame at an empty spot explains why nothing happened", async () => {
  // ซ่อน track ภาพแล้วที่ Playhead จึงไม่มีภาพ
  await button("ซ่อน ภาพ 1").click();
  await page.keyboard.press("Shift+F");
  await page.getByText("ที่ Playhead ไม่มีภาพ").waitFor();
  await waitRanges("ภาพ 1", [[0, 120]]);
});
