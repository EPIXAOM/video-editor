// Marker แบบจุดและแบบช่วง และการส่งออกเฉพาะช่วงหรือเฉพาะเสียง ในโปรแกรมจริง
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const out = join(work, "ผลงาน");
let app;
let page;
const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.getByRole("dialog", { name: "ส่งออก", exact: true });
const field = (name) => dialog().getByLabel(name, { exact: true });
const strip = () => page.getByTestId("marker-strip");
const shot = (name) => process.env.VE_SHOTS && page.screenshot({ path: join(process.env.VE_SHOTS, `${name}.png`) });
const probe = (file) =>
  JSON.parse(execFileSync(ffmpeg.replace("ffmpeg.exe", "ffprobe.exe"), ["-v", "error", "-show_streams", "-show_format", "-of", "json", file]));
const markers = async () => (await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("session_view"))).project.markers ?? [];
const clipBox = () => page.locator("[role=option][data-start]").first().boundingBox();

async function waitFor(check, what) {
  for (let i = 0; i < 200; i++) {
    if (await check()) return;
    await page.waitForTimeout(50);
  }
  await shot("fail");
  assert.fail(what);
}
/** ตำแหน่ง x ของเฟรม คลิปแรกยาว 120 เฟรมเริ่มที่ 0 */
async function xOf(frame) {
  const box = await clipBox();
  return box.x + (frame * box.width) / 120;
}
async function drag(from, to, y) {
  await page.mouse.move(from, y);
  await page.mouse.down();
  await page.mouse.move((from + to) / 2, y, { steps: 3 });
  await page.mouse.move(to, y, { steps: 3 });
  await page.mouse.up();
}
const stripY = async () => (await strip().boundingBox()).y + 10;
async function exportTo(name) {
  const file = join(out, name);
  answerDialog(file);
  await button("เลือกที่บันทึกแล้วส่งออก").click();
  await page.getByRole("heading", { name: "ส่งออกเสร็จแล้ว" }).waitFor({ timeout: 90_000 });
  await shot(`export-done-${name}`);
  await button("ปิด").click();
  return probe(file);
}

before(async () => {
  resetWork();
  mkdirSync(out);
  const path = join(work, "ต้นฉบับ.mp4");
  execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=4", "-f", "lavfi", "-i", "sine=440:r=48000:d=4", "-c:v", "libopenh264", path]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [path]);
  await page.getByText("เพิ่ม 1 ไฟล์").waitFor();
  await page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button").first().dblclick();
  await page.locator("[role=option][data-start]").first().waitFor();
  await page.keyboard.press("Shift+Z");
  await page.waitForTimeout(200);
});
after(() => app?.crash());

test("dragging the strip marks an area that can be moved and resized", async () => {
  const y = await stripY();
  await drag(await xOf(30), await xOf(75), y);
  await waitFor(async () => (await markers()).length === 1, "one marker");
  let [m] = await markers();
  assert.ok(Math.abs(m.start - 30) <= 1 && Math.abs(m.length - 45) <= 2, JSON.stringify(m));
  await shot("marker-range");

  // ขอบขวาดูดติดท้ายคลิป
  await drag((await xOf(m.start + m.length)) - 2, (await xOf(120)) - 3, y);
  await waitFor(async () => (await markers())[0].start + (await markers())[0].length === 120, "end snaps to the clip end");
  // ลากย้ายทั้งช่วง ความยาวเท่าเดิม
  const length = (await markers())[0].length;
  await drag(await xOf(80), await xOf(65), y);
  await waitFor(async () => Math.abs((await markers())[0].start + 15 - m.start) <= 1, "moved left");
  assert.equal((await markers())[0].length, length);
  await page.keyboard.press("Control+Z");
  await waitFor(async () => (await markers())[0].start === m.start, "undo moves it back in one step");

  // Escape ระหว่างลากไม่เปลี่ยนอะไร
  const before = JSON.stringify(await markers());
  await page.mouse.move(await xOf(5), y);
  await page.mouse.down();
  await page.mouse.move(await xOf(20), y, { steps: 3 });
  await page.getByTestId("marker-new").waitFor();
  await page.keyboard.press("Escape");
  await page.mouse.up();
  assert.equal(JSON.stringify(await markers()), before);
});

test("M adds a point, and names, colours and times are editable", async () => {
  await page.keyboard.press("Home");
  for (let i = 0; i < 10; i++) await page.keyboard.press("ArrowRight");
  await page.keyboard.press("m");
  await waitFor(async () => (await markers()).length === 2, "point is added");
  const point = (await markers())[0];
  assert.deepEqual([point.start, point.length], [10, 0]);
  // กด M ซ้ำที่เดิมเปิดหน้าต่างแก้
  await page.keyboard.press("m");
  const edit = page.getByRole("dialog", { name: "แก้ Marker" });
  await edit.getByLabel("ชื่อ").fill("เปิดเรื่อง");
  await edit.getByRole("radio", { name: "แดง" }).click();
  await shot("marker-dialog");
  await edit.getByLabel("เวลาจบของ Marker").fill("0:25");
  await button("บันทึก", edit).click();
  await waitFor(async () => (await markers())[0].name === "เปิดเรื่อง", "saved");
  const [m] = await markers();
  assert.deepEqual([m.start, m.length, m.color], [10, 15, "red"]);
  // ไป Marker ถัดไปและก่อนหน้า
  const playhead = async () => Math.round(((await page.getByTestId("playhead").boundingBox()).x - (await xOf(0))) / (((await clipBox()).width) / 120));
  await page.keyboard.press("Shift+ArrowRight");
  await waitFor(async () => (await playhead()) === 25, "next edge");
  await page.keyboard.press("Shift+ArrowLeft");
  await waitFor(async () => (await playhead()) === 10, "previous edge");
});

test("a marked area is exported alone, with sound", async () => {
  await page.locator("[data-marker]").first().click({ button: "right" });
  await page.getByRole("menuitem", { name: "ส่งออกเฉพาะช่วงนี้" }).click();
  await dialog().waitFor();
  assert.match(await field("ช่วง").evaluate((s) => s.selectedOptions[0].textContent), /^เปิดเรื่อง · 00:00:00:10 ถึง 00:00:00:25$/);
  await dialog().getByText("ความยาว 00:00:00:15").waitFor();
  await waitFor(() => button("เลือกที่บันทึกแล้วส่งออก").isEnabled(), "encoders are checked");
  await shot("export-range");
  const { streams } = await exportTo("ช่วง.mp4");
  const video = streams.find((s) => s.codec_type === "video");
  assert.equal(Number(video.nb_frames), 15);
  const audio = streams.find((s) => s.codec_type === "audio");
  assert.ok(Math.abs(Number(audio.duration) - 0.5) < 0.05, audio.duration);
});

test("sound alone, whole or a typed range, and the whole timeline is the default again", async () => {
  await page.keyboard.press("Control+E");
  await dialog().waitFor();
  assert.equal(await field("ช่วง").inputValue(), "all");
  await field("Preset").selectOption("เฉพาะเสียง MP3");
  await dialog().getByText("เฉพาะเสียง · ความยาว 00:00:04:00").waitFor();
  await shot("export-sound");
  assert.equal(await field("Codec ภาพ").count(), 0);
  const mp3 = await exportTo("เพลง.mp3");
  assert.deepEqual(mp3.streams.map((s) => s.codec_name), ["mp3"]);
  assert.ok(Math.abs(Number(mp3.format.duration) - 4) < 0.1, mp3.format.duration);

  await page.keyboard.press("Control+E");
  await field("ไฟล์").selectOption("wav");
  await field("ช่วง").selectOption("custom");
  await field("เริ่มส่งออกที่").fill("1:00");
  await field("เริ่มส่งออกที่").press("Enter");
  await field("จบส่งออกที่").fill("2:15");
  await field("จบส่งออกที่").press("Enter");
  await waitFor(() => dialog().getByText("ความยาว 00:00:01:15").isVisible(), "typed range");
  const wav = await exportTo("ช่วง.wav");
  assert.deepEqual(wav.streams.map((s) => s.codec_name), ["pcm_s24le"]);
  assert.equal(Number(wav.format.duration), 1.5);
});
