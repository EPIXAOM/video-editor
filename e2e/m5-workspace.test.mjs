// แถบ Workspace และหน้า Cut: เปลี่ยนหน้าแล้วงานและ Playhead อยู่ครบ และจำหน้าที่ใช้ล่าสุด
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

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

before(async () => {
  resetWork();
  execFileSync(ffmpeg, [
    "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=4", "-f", "lavfi", "-i", "sine=f=440:d=4",
    "-c:v", "libopenh264", "-shortest", numbered,
  ]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [numbered]);
  await page.getByText("เพิ่ม 1 ไฟล์").waitFor();
  await waitRanges("ภาพ 1", []);
});
after(() => app?.crash());

const tab = (name) => page.getByRole("tab", { name, exact: true });
const inspector = () => page.getByRole("complementary", { name: "รายละเอียด" });
const cutTools = () => page.getByRole("toolbar", { name: "เครื่องมือ Cut" });

test("the Cut page has a large monitor, quick tools and no detail panel", async () => {
  assert.equal(await tab("ตัดต่อ").getAttribute("aria-selected"), "true");
  await inspector().waitFor();
  await page.keyboard.press("Control+Digit2");
  await cutTools().waitFor();
  assert.equal(await tab("Cut").getAttribute("aria-selected"), "true");
  assert.equal(await inspector().count(), 0);
  await page.screenshot({ path: join(work, "cut.png") });
});

test("files go onto the timeline from the Cut tools", async () => {
  await files().first().click();
  await cutTools().getByRole("button", { name: "วางต่อท้าย Timeline" }).click();
  await waitRanges("ภาพ 1", [[0, 120]]);
  await playhead(40);
  await files().first().click();
  await cutTools().getByRole("button", { name: "แทรกที่ Playhead" }).click();
  await waitRanges("ภาพ 1", [[0, 40], [40, 160], [160, 240]]);
  await page.locator("[data-testid=timeline]").click({ position: { x: 5, y: 5 } }).catch(() => {});
  await playhead(100);
  await cutTools().getByRole("button", { name: "ตัดที่ Playhead" }).click();
  await waitRanges("ภาพ 1", [[0, 40], [40, 100], [100, 160], [160, 240]]);
});

test("switching back keeps the work, the playhead and the undo history", async () => {
  await tab("ตัดต่อ").click();
  await inspector().waitFor();
  assert.equal(await cutTools().count(), 0);
  await waitRanges("ภาพ 1", [[0, 40], [40, 100], [100, 160], [160, 240]]);
  assert.equal(await page.locator("section[aria-label='จอภาพ'] canvas").getAttribute("data-frame"), "100");
  await page.keyboard.press("Control+Z");
  await waitRanges("ภาพ 1", [[0, 40], [40, 160], [160, 240]]);
});

test("the last workspace is remembered", async () => {
  await page.keyboard.press("Control+Digit2");
  await cutTools().waitFor();
  await app.crash();
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await cutTools().waitFor();
  assert.equal(await tab("Cut").getAttribute("aria-selected"), "true");
  await tab("ตัดต่อ").click();
});
