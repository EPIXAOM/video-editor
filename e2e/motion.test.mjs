// หน้า Effects: ทำการเคลื่อนไหวด้วย Keyframe เก็บเป็น Preset แล้วใช้กับคลิปอื่น
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const file = join(work, "เด้งเข้า.vefx");
const shots = process.env.VE_SHOTS;
let app;
let page;
const button = (name) => page.getByRole("button", { name, exact: true });
const field = (name) => page.locator("[data-testid=keyframes]").getByLabel(name, { exact: true });
const lane = (id) => page.locator(`[data-lane="${id}"]`);
const project = () => page.evaluate(async () => (await window.__TAURI_INTERNALS__.invoke("session_view")).project);
const clip = async (n) => (await project()).tracks[0].clips[n];
const keys = async (n, param) => ((await clip(n)).transform?.[param]?.keyframes ?? []).map((k) => [k.frame, k.value]);
const blur = () => page.evaluate(() => document.activeElement?.blur());
const panel = () => page.locator("section[aria-label='Keyframe']");

async function waitFor(check, what) {
  for (let i = 0; i < 100; i++) {
    if (await check()) return;
    await page.waitForTimeout(50);
  }
  assert.fail(what);
}
const keysAre = async (n, param, expected) => {
  const wanted = JSON.stringify(expected);
  for (let i = 0; i < 60 && JSON.stringify(await keys(n, param)) !== wanted; i++) await page.waitForTimeout(50);
  assert.deepEqual(await keys(n, param), expected);
};
async function goTo(frame) {
  await blur();
  await page.keyboard.press("Home");
  for (let i = 0; i < frame; i++) await page.keyboard.press("ArrowRight");
}
async function setField(name, value) {
  await field(name).fill(String(value));
  await field(name).press("Enter");
  await waitFor(async () => Number(await field(name).inputValue()) === value, `${name} = ${value}`);
}
const key = (id, frame) => lane(id).locator(`[data-frame="${frame}"]`);
/** จำนวนพิกเซลต่อเฟรมบนแผง Keyframe จากระยะของสอง Keyframe */
async function drag(target, frames, scale) {
  const box = await target.boundingBox();
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + (frames * scale) / 2, y, { steps: 3 });
  await page.mouse.move(x + frames * scale, y, { steps: 3 });
  await page.mouse.up();
}
let scale;

before(async () => {
  resetWork();
  const path = join(work, "ภาพ.mp4");
  execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30:d=2", "-c:v", "libopenh264", "-b:v", "4M", path]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [path]);
  const tile = page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button").first();
  await tile.waitFor();
  for (const n of [1, 2]) {
    await tile.dblclick();
    await waitFor(async () => (await project()).tracks[0].clips.length === n, `clip ${n}`);
  }
  await goTo(0);
  await page.getByRole("listbox", { name: "เสียง 1", exact: true }).click({ position: { x: 200, y: 20 } });
  await goTo(0);
  await page.getByRole("tab", { name: "Effects", exact: true }).click();
});
after(() => app?.crash());

test("the page opens on the clip under the playhead and teaches the first step", async () => {
  await panel().waitFor();
  assert.equal(await page.getByLabel("คลิปที่กำลังทำ").inputValue(), (await clip(0)).id);
  await page.getByText("เริ่มทำการเคลื่อนไหว").waitFor();
  assert.ok(await button("บันทึกเป็น Effect").isDisabled());
});

test("keyframes are made on the page and appear in their lanes", async () => {
  await goTo(5);
  await setField("ขนาด (%)", 20);
  await field("Keyframe ของขนาด").click();
  await setField("หมุน (°)", -90);
  await field("Keyframe ของหมุน").click();
  await goTo(25);
  await setField("ขนาด (%)", 100);
  await setField("หมุน (°)", 0);
  await keysAre(0, "scale", [[5, 20], [25, 100]]);
  await keysAre(0, "rotation", [[5, -90], [25, 0]]);
  const [a, b] = [await key("scale", 5).boundingBox(), await key("scale", 25).boundingBox()];
  scale = (b.x - a.x) / 20;
});

test("dragging moves one keyframe, or everything at a time from the top row", async () => {
  await drag(key("scale", 25), 7, scale);
  await keysAre(0, "scale", [[5, 20], [32, 100]]);
  await keysAre(0, "rotation", [[5, -90], [25, 0]]);
  await blur();
  await page.keyboard.press("Control+Z");
  await keysAre(0, "scale", [[5, 20], [25, 100]]);
  await drag(page.getByLabel("Keyframe ทุกค่าที่เฟรม 5", { exact: true }), -30, scale);
  await keysAre(0, "scale", [[0, 20], [25, 100]]);
  await keysAre(0, "rotation", [[0, -90], [25, 0]]);
});

test("a marquee selects several, and their pace changes together", async () => {
  const [a, b] = [await key("scale", 0).boundingBox(), await key("rotation", 25).boundingBox()];
  await page.mouse.move(b.x + 40, b.y + 18);
  await page.mouse.down();
  await page.mouse.move(a.x - 3, a.y - 4, { steps: 5 });
  await page.mouse.up();
  await page.getByText("เลือก 4 Keyframe").waitFor();
  await page.getByLabel("จังหวะของ Keyframe ที่เลือก").selectOption("easeOut");
  await waitFor(async () => (await clip(0)).transform.rotation.keyframes.every((k) => k.interpolation.type === "easeOut"), "eased");
  // เลือกจังหวะแล้วคีย์ลัดยังใช้ได้ทันที
  await page.keyboard.press("Control+Z");
  await waitFor(async () => (await clip(0)).transform.scale.keyframes[0].interpolation.type === "linear", "undone");
  await page.keyboard.press("Control+Y");
  await waitFor(async () => (await clip(0)).transform.scale.keyframes[0].interpolation.type === "easeOut", "redone");
});

test("Delete removes keyframes but never the clip", async () => {
  await key("rotation", 25).click();
  await page.keyboard.press("Delete");
  await keysAre(0, "rotation", [[0, -90]]);
  await page.keyboard.press("Delete");
  await page.waitForTimeout(200);
  assert.equal((await project()).tracks[0].clips.length, 2);
  await page.keyboard.press("Control+Z");
  await keysAre(0, "rotation", [[0, -90], [25, 0]]);
});

test("the graph shows the value and dragging a point changes it", async () => {
  await button("กราฟของขนาด").click();
  const point = lane("scale").locator("[data-graph-key='25']");
  const box = await point.boundingBox();
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y - 20, { steps: 6 });
  if (shots) await page.screenshot({ path: join(shots, "motion-page.png") });
  const [dot, view] = [await point.boundingBox(), await page.locator("[data-testid=keyframes]").boundingBox()];
  assert.ok(dot.y > view.y && dot.y + dot.height < view.y + view.height, "the point stays in view");
  await page.mouse.up();
  await waitFor(async () => (await keys(0, "scale"))[1][1] > 105, "bigger");
  assert.equal((await keys(0, "scale"))[1][0], 25);
  await page.keyboard.press("Control+Z");
  await keysAre(0, "scale", [[0, 20], [25, 100]]);
  await button("กราฟของขนาด").click();
});

test("zooming keeps lanes usable and scrubbing the ruler moves the playhead", async () => {
  for (let i = 0; i < 3; i++) await button("ขยายเวลา").click();
  const [a, b] = [await key("scale", 0).boundingBox(), await key("scale", 25).boundingBox()];
  if (b) assert.ok(b.x - a.x > 25 * scale * 1.5);
  await button("ให้เห็นทั้งคลิป").click();
  const ruler = await page.locator("[data-testid=keyframe-ruler]").boundingBox();
  await page.mouse.click(ruler.x + 14 + 40 * scale, ruler.y + 10);
  await page.waitForTimeout(200);
  const line = await page.locator("[data-testid=keyframe-playhead]").boundingBox();
  assert.ok(Math.abs(line.x - (ruler.x + 14 + 40 * scale)) <= scale, "playhead follows");
});

test("the motion is saved as a preset and used on another clip", async () => {
  await button("ใส่ เบลอ").click();
  await waitFor(async () => (await clip(0)).effects?.length === 1, "blur");
  await button("บันทึกเป็น Effect").click();
  await page.getByText("เก็บ Effect 1 ตัว และ การเคลื่อนไหวของขนาด หมุน").waitFor();
  await page.getByLabel("ชื่อ Preset", { exact: true }).fill("เด้งเข้า");
  if (shots) await page.screenshot({ path: join(shots, "motion-save.png") });
  await button("บันทึก Preset").click();
  await page.getByText("บันทึก Preset “เด้งเข้า” แล้ว").waitFor();
  await page.getByRole("tab", { name: "Preset", exact: true }).click();
  await page.getByText("เคลื่อนไหว: ขนาด หมุน · เบลอ").waitFor();

  await page.getByLabel("คลิปที่กำลังทำ").selectOption((await clip(1)).id);
  await setField("ขนาด (%)", 50);
  await page.getByLabel("วาง Keyframe ที่").selectOption("end");
  await button("ใช้ Preset เด้งเข้า").click();
  // คลิปยาว 60 เฟรม ภาพที่ย่อไว้ 50% ขยายจาก 10% มาหยุดที่ 50%
  await keysAre(1, "scale", [[34, 10], [59, 50]]);
  await keysAre(1, "rotation", [[34, -90], [59, 0]]);
  assert.equal((await clip(1)).effects.length, 1);
  if (shots) await page.screenshot({ path: join(shots, "motion-applied.png") });
  await page.getByLabel("วาง Keyframe ที่").selectOption("stretch");
  await page.getByLabel("คงตำแหน่งและขนาดของคลิปไว้").click();
  await button("ใช้ Preset เด้งเข้า").click();
  await keysAre(1, "scale", [[0, 20], [25, 100]]);
});

test("a motion travels as a file", async () => {
  answerDialog(file);
  await button("ส่งออก Preset เด้งเข้า").click();
  await page.getByText(`ส่งออก Preset แล้วที่ ${file}`).waitFor();
  const saved = JSON.parse(readFileSync(file, "utf8"));
  assert.deepEqual([saved.version, saved.motion.duration, Object.keys(saved.motion.params)], [2, 60, ["scale", "rotation"]]);
  answerDialog(file);
  await button("นำเข้าไฟล์").click();
  await button("ใช้ Preset เด้งเข้า (2)").waitFor();
});

test("the timeline is one tab away, and presets work from the edit page", async () => {
  await page.getByRole("tab", { name: "Timeline", exact: true }).click();
  await page.getByRole("listbox", { name: "ภาพ 1", exact: true }).getByRole("option").nth(0).click({ position: { x: 30, y: 40 } });
  await page.getByRole("tab", { name: "Keyframe", exact: true }).click();
  assert.equal(await page.getByLabel("คลิปที่กำลังทำ").inputValue(), (await clip(0)).id);
  await page.getByRole("tab", { name: "ตัดต่อ", exact: true }).click();
  await page.getByRole("tablist", { name: "รายการทางซ้าย" }).getByRole("tab", { name: "Effect", exact: true }).click();
  await page.getByRole("tab", { name: "Preset", exact: true }).click();
  await button("ใช้ Preset เด้งเข้า").waitFor();
});
