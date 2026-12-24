// ความเร็วคลิปและความเร็วการเล่น กับวิดีโอที่ฝังหมายเลขเฟรมไว้ในภาพ
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const numbered = join(work, "หมายเลข.mp4");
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

const exported = async (name) => {
  const path = join(work, name);
  answerDialog(path);
  await page.keyboard.press("Control+Shift+E");
  await page.getByText(`บันทึกภาพแล้วที่ ${path}`).waitFor();
  return frameNumber(path);
};
const speedField = () => page.getByLabel("ความเร็วคลิป (%)");

test("a faster clip is shorter, shows every other frame and keeps sound with picture", async () => {
  await lane("ภาพ 1").getByRole("option").first().click({ position: { x: 30, y: 10 } });
  await speedField().fill("200");
  await speedField().press("Enter");
  await waitRanges("ภาพ 1", [[0, 60]]);
  await waitRanges("เสียง 1", [[0, 60]]);
  assert.equal(await page.getByTestId("clip-speed").first().innerText(), "200%");
  await playhead(10);
  assert.equal(await exported("เร็ว.png"), 20);
});

test("a slower clip pushes nothing past the end of its file and undoes in one step", async () => {
  await page.getByRole("button", { name: "50%", exact: true }).click();
  await waitRanges("ภาพ 1", [[0, 240]]);
  await waitRanges("เสียง 1", [[0, 240]]);
  await playhead(21);
  assert.equal(await exported("ช้า.png"), 10);
  await page.locator("[data-testid=timeline]").click({ position: { x: 5, y: 5 } }).catch(() => {});
  await page.keyboard.press("Control+Z");
  await waitRanges("ภาพ 1", [[0, 60]]);
  await page.keyboard.press("Control+Z");
  await waitRanges("ภาพ 1", [[0, 120]]);
  await waitRanges("เสียง 1", [[0, 120]]);
});

test("J and L change the playback speed and 200% plays in half the time", async () => {
  const speed = page.getByLabel("ความเร็วการเล่น");
  await page.keyboard.press("Home");
  await page.keyboard.press("KeyL");
  await button("หยุด (Space)").waitFor();
  assert.equal(await speed.inputValue(), "100");
  await page.keyboard.press("KeyL");
  await page.waitForFunction(() => document.querySelector("select[aria-label='ความเร็วการเล่น']").value === "200");
  await button("เล่น").waitFor({ timeout: 10_000 });
  await page.keyboard.press("Home");
  const started = Date.now();
  await page.keyboard.press("Space");
  await button("หยุด (Space)").waitFor();
  await button("เล่น").waitFor({ timeout: 10_000 });
  const seconds = (Date.now() - started) / 1000;
  console.log(`4 seconds of timeline played at 200% in ${seconds.toFixed(2)} s`);
  assert.ok(seconds > 1.6 && seconds < 3, String(seconds));
  await speed.selectOption("100");
  await page.keyboard.press("KeyJ");
  await page.waitForFunction(() => document.querySelector("select[aria-label='ความเร็วการเล่น']").value === "50");
  await page.keyboard.press("Space");
  await button("เล่น").waitFor();
});
