// M7: Transition ในแผงรายละเอียด หน้า Effects และบน Timeline
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, clipTab, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

let app;
let page;
const button = (name) => page.getByRole("button", { name, exact: true });
const tile = (name) => page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button", { hasText: name });
const clips = () => page.getByRole("listbox", { name: "ภาพ 1", exact: true }).getByRole("option");
const field = (name) => page.getByLabel(name, { exact: true });
const marks = () => page.locator("[data-transition]").evaluateAll((all) => all.map((m) => m.dataset.transition));
const blur = () => page.evaluate(() => document.activeElement?.blur());

async function waitFor(check, what) {
  for (let i = 0; i < 100; i++) {
    if (await check()) return;
    await page.waitForTimeout(50);
  }
  assert.fail(what);
}
const marksAre = (...kinds) => waitFor(async () => JSON.stringify(await marks()) === JSON.stringify(kinds), `marks ${kinds}`);

/** สีเฉลี่ยของภาพที่ Playhead จาก "บันทึกเฟรมเป็นภาพ" */
let shots = 0;
async function colour() {
  const path = join(work, `เฟรม ${++shots}.png`);
  answerDialog(path);
  await blur();
  await page.keyboard.press("Control+Shift+E");
  await page.getByText(`บันทึกภาพแล้วที่ ${path}`).waitFor();
  return [...execFileSync(ffmpeg, ["-v", "error", "-i", path, "-vf", "scale=1:1:flags=area", "-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])];
}
async function goTo(frame) {
  await blur();
  await page.keyboard.press("Home");
  for (let i = 0; i < frame; i++) await page.keyboard.press("ArrowRight");
}

before(async () => {
  resetWork();
  const files = [["แดง", "0xC03030"], ["น้ำเงิน", "0x3030C0"]].map(([name, colour]) => {
    const path = join(work, `${name}.mp4`);
    execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", `color=c=${colour}:s=640x360:r=30:d=1`, "-c:v", "libopenh264", "-b:v", "2M", path]);
    return path;
  });
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, files);
  await page.getByText("เพิ่ม 2 ไฟล์").waitFor();
  for (const [i, name] of ["แดง", "น้ำเงิน"].entries()) {
    await tile(name).dblclick();
    await waitFor(async () => (await clips().count()) === i + 1, `${name} placed`);
  }
  await blur();
  await page.keyboard.press("Shift+KeyZ");
  await clips().nth(1).click({ position: { x: 60, y: 40 } });
  await clipTab(page, "เอฟเฟกต์");
  await field("Transition ต้นคลิป").waitFor();
});
after(() => app?.crash());

test("a dissolve mixes both clips at the cut and says that pictures are held", async () => {
  await field("Transition ต้นคลิป").selectOption("crossDissolve");
  await marksAre("crossDissolve");
  // ใช้ไฟล์เต็มความยาว จึงไม่มีภาพสำรองนอกจุดตัด
  await page.getByText(/ไฟล์มีภาพไม่พอนอกจุดตัด จึงค้างภาพสุดท้ายของคลิปหน้า/).waitFor();
  await goTo(30);
  const [r, , b] = await colour();
  assert.ok(r > 90 && r < 150 && b > 90 && b < 150, `mixed at the cut: ${r} ${b}`);
  // คลิกแถบบน Timeline เปิดแท็บของ Transition ให้เอง
  await clipTab(page, "ภาพ");
  await page.locator("[data-transition]").click();
  await field("Transition ต้นคลิป").waitFor();
  // คลิปหน้าเห็น Transition เดียวกันที่ท้ายคลิป
  await clips().nth(0).click({ position: { x: 60, y: 40 } });
  await waitFor(async () => (await field("Transition ท้ายคลิป").inputValue()) === "crossDissolve", "shared with the clip before");
});

test("duration and parameters change, reset and undo", async () => {
  await field("ความยาว Transition ท้ายคลิป (s)").fill("0.4");
  await field("ความยาว Transition ท้ายคลิป (s)").press("Enter");
  const width = () => page.locator("[data-transition]").evaluate((m) => m.getBoundingClientRect().width);
  const clipWidth = (await clips().nth(0).boundingBox()).width;
  await waitFor(async () => Math.abs((await width()) / clipWidth - 0.4) < 0.03, "bar is 0.4 of a one-second clip");
  await field("Transition ท้ายคลิป").selectOption("dipToWhite");
  await marksAre("dipToWhite");
  assert.equal(await field("ความยาว Transition ท้ายคลิป (s)").inputValue(), "0.4", "length kept");
  await goTo(30);
  const white = await colour();
  assert.ok(white.every((v) => v > 235), `white at the cut: ${white}`);
  await field("Transition ท้ายคลิป").selectOption("wipe");
  await marksAre("wipe");
  await field("ทิศทางของ Transition ท้ายคลิป").selectOption({ label: "บนลงล่าง" });
  await waitFor(() => button("คืนค่าเริ่มต้นของ Transition ท้ายคลิป").isEnabled(), "changed");
  await button("คืนค่าเริ่มต้นของ Transition ท้ายคลิป").click();
  await waitFor(async () => (await field("ทิศทางของ Transition ท้ายคลิป").inputValue()) === "0", "reset");
  await button("ลบ Transition ท้ายคลิป").click();
  await marksAre();
  await blur();
  await page.keyboard.press("Control+Z");
  await marksAre("wipe");
});

test("the effects page adds a fade out, and the preview button plays it", async () => {
  await blur();
  await page.keyboard.press("Control+Digit3");
  assert.equal(await page.getByRole("tab", { name: "Effects", exact: true }).getAttribute("aria-selected"), "true");
  await page.getByRole("tab", { name: "Timeline", exact: true }).click();
  await clips().nth(1).click({ position: { x: 60, y: 40 } });
  await page.getByRole("tab", { name: "Transition", exact: true }).click();
  await button("ใส่ Fade Out").click();
  await marksAre("wipe", "fadeOut");
  await goTo(59);
  const end = await colour();
  assert.ok(end[2] < 40, `almost black on the last frame: ${end}`);
  await page.getByLabel("Transition", { exact: true }).getByRole("button", { name: "▶ ดูตัวอย่าง" }).last().click();
  await button("หยุด (Space)").waitFor();
  await button("เล่น").waitFor();
});

test("copied clips keep their effects and transitions", async () => {
  await clips().nth(1).click({ position: { x: 60, y: 40 } });
  await blur();
  await page.keyboard.press("Control+D");
  await waitFor(async () => (await clips().count()) === 3, "third clip");
  await page.keyboard.press("Shift+KeyZ");
  // Wipe ที่ต้นคลิปมาด้วยและคร่อมจุดตัดใหม่ จึงแทน Fade Out ของคลิปหน้า
  await marksAre("wipe", "wipe", "fadeOut");
  await page.keyboard.press("Control+Z");
  await marksAre("wipe", "fadeOut");
});
