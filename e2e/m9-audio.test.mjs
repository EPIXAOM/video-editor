// M9: หน้า Audio ในโปรแกรมจริง: Mixer มาตรวัด Filter Preset ระดับเสียงของคลิป และ Crossfade
// เสียงทดสอบเบามาก (-40 dB) เพราะออกลำโพงจริง
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, clipTab, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const project = join(work, "เสียง.veproj");
let app;
let page;
const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const field = (name, scope = page) => scope.getByLabel(name, { exact: true });
const lane = (name) => page.getByRole("listbox", { name, exact: true }).getByRole("option");
const strip = (name) => page.getByRole("group", { name: `ช่อง ${name}`, exact: true });
const panel = () => page.locator("aside[aria-label='Filter เสียง']");
const cards = () => panel().getByRole("listitem").filter({ has: page.getByRole("checkbox") });
const names = () => cards().evaluateAll((all) => all.map((c) => c.getAttribute("aria-label").replace("Filter ", "")));
const value = async (name) => Number(await field(name).inputValue());
const shot = (name) => process.env.VE_SHOTS && page.screenshot({ path: join(process.env.VE_SHOTS, `${name}.png`) });

async function waitFor(check, what) {
  for (let i = 0; i < 100; i++) {
    if (await check()) return;
    await page.waitForTimeout(50);
  }
  await shot(`fail-${what}`);
  assert.fail(what);
}
const reads = (name, wanted) => waitFor(async () => (await value(name)) === wanted, `${name} = ${wanted}`);
const lists = (...wanted) => waitFor(async () => (await names()).join() === wanted.join(), `filters ${wanted}`);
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
/** ระดับที่มาตรวัดแสดงอยู่ [ซ้าย, ขวา] เป็น dB */
const meter = (name) =>
  page.getByRole("img", { name: `มาตรวัดเสียงของ ${name}`, exact: true }).locator("[data-side]")
    .evaluateAll((all) => all.map((s) => Number(s.dataset.db)));
const around = (got, wanted) => got.every((v, i) => Math.abs(v - wanted[i]) < 1.5);
const measures = (name, wanted) => waitFor(async () => around(await meter(name), wanted), `meter ${name} ${wanted}`);
const frame = async () => {
  const [h, m, s, f] = (await page.getByTestId("timecode").textContent()).split(":").map(Number);
  return ((h * 60 + m) * 60 + s) * 30 + f;
};

before(async () => {
  resetWork();
  const path = join(work, "โทน.mp4");
  execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30:d=6", "-f", "lavfi", "-i",
    "aevalsrc='0.01*sin(880*PI*t)|0.01*sin(880*PI*t)':s=48000:d=6", "-c:v", "libopenh264", "-b:v", "4M", "-c:a", "aac", path]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [path]);
  await page.getByText("เพิ่ม 1 ไฟล์").waitFor();
  for (const n of [1, 2]) {
    await page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button").first().dblclick();
    await waitFor(async () => (await lane("เสียง 1").count()) === n, `clip ${n}`);
  }
  await blur();
  await page.keyboard.press("Shift+KeyZ");
  await page.keyboard.press("Home");
  await page.keyboard.press("Control+Digit5");
  await panel().waitFor();
});
after(() => app?.crash());

test("meters move while playing and mixer changes are heard at once", async () => {
  assert.deepEqual(await meter("เสียง 1"), [-60, -60]);
  await page.keyboard.press("Space");
  await measures("เสียง 1", [-40, -40]);
  await measures("Master", [-40, -40]);
  await shot("audio-playing");
  const before = await frame();
  await field("Volume ของ เสียง 1 (dB)").fill("-10");
  await field("Volume ของ เสียง 1 (dB)").press("Enter");
  await measures("เสียง 1", [-50, -50]);
  await field("Pan ของ เสียง 1").focus();
  await page.keyboard.press("Home");
  await measures("เสียง 1", [-50, -60]);
  await button("Mute เสียง 1").click();
  await measures("Master", [-60, -60]);
  await button("Mute เสียง 1").click();
  await measures("Master", [-50, -60]);
  assert.ok((await frame()) > before, "still playing on");
  assert.equal(await button("หยุด (Space)").count(), 1, "never stopped");
  assert.match(await button("Peak ของ เสียง 1").textContent(), /^-(39|40)\.\d$/);
  await blur();
  await page.keyboard.press("Space");
  await measures("Master", [-60, -60]);
  await button("Peak ของ เสียง 1").click();
  assert.equal(await button("Peak ของ เสียง 1").textContent(), "–");
  // ปรับสี่ครั้ง (Volume, Pan, Mute สองครั้ง) เลิกทำได้ครบ
  for (let i = 0; i < 4; i++) await undo();
  await reads("Volume ของ เสียง 1 (dB)", 0);
  await reads("Pan ของ เสียง 1", 0);
});

test("dragging the fader is one undo, and a double click resets it", async () => {
  const fader = await field("Volume ของ เสียง 1").boundingBox();
  const x = fader.x + fader.width / 2;
  const at = (db) => fader.y + fader.height * (1 - (db + 60) / 72);
  await drag([x, at(0)], [x, at(-30)]);
  await waitFor(async () => Math.abs((await value("Volume ของ เสียง 1 (dB)")) + 30) < 4, "the fader follows the mouse");
  await undo();
  await reads("Volume ของ เสียง 1 (dB)", 0);
  await type("Volume ของ Master (dB)", -3);
  await field("Volume ของ Master").dblclick();
  await reads("Volume ของ Master (dB)", 0);
  await field("Gain ของ เสียง 1").focus();
  for (let i = 0; i < 4; i++) await page.keyboard.press("ArrowRight");
  await strip("เสียง 1").getByText("+2.0", { exact: true }).waitFor();
  await field("Gain ของ เสียง 1").dblclick();
  await strip("เสียง 1").getByText("0.0", { exact: true }).waitFor();
});

test("filters: add, adjust, preset, reorder, disable, reset and remove", async () => {
  const add = field("เพิ่ม Filter");
  assert.equal(await add.locator("option").count(), 13, "twelve filters and the prompt");
  await add.selectOption("compressor");
  await lists("Compressor");
  await type("ThresholdของCompressor (dB)", -30);
  await field("ค่าสำเร็จรูปของCompressor").selectOption({ label: "คุมเสียงแรง ๆ" });
  await reads("RatioของCompressor (:1)", 8);
  await reads("ThresholdของCompressor (dB)", -24);
  await undo();
  await reads("ThresholdของCompressor (dB)", -30);
  await add.selectOption("equalizer");
  await lists("Compressor", "Equalizer");
  await button("ย้ายEqualizerขึ้น").click();
  await lists("Equalizer", "Compressor");

  await page.locator("[data-curve=ready]").waitFor();
  const flat = await page.locator("[data-curve] polyline").getAttribute("points");
  const point = page.locator("[data-band=กลาง]");
  await point.scrollIntoViewIfNeeded();
  const box = await point.boundingBox();
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  await drag([x, y], [x + 30, y - 20]);
  await waitFor(async () => (await value("เสียงกลางของEqualizer (dB)")) > 4, "the point raises the band");
  assert.ok((await value("ความถี่เสียงกลางของEqualizer (Hz)")) > 1300);
  await waitFor(async () => (await page.locator("[data-curve] polyline").getAttribute("points")) !== flat, "the curve follows");
  await shot("audio-filters");
  await undo();
  await reads("เสียงกลางของEqualizer (dB)", 0);

  // แถบเลื่อนของเวลาเป็นแบบ log แต่ค่าต้องตรงกับช่องตัวเลข
  await field("แถบเลื่อนReleaseของCompressor").focus();
  await page.keyboard.press("End");
  await reads("ReleaseของCompressor (ms)", 2000);
  await page.keyboard.press("Home");
  await reads("ReleaseของCompressor (ms)", 5);

  // ช่องเปลี่ยนเมื่อ Rust ตอบกลับ จึงคลิกแล้วรอผล แทนการใช้ check()
  await field("เปิดใช้Compressor").click();
  await strip("เสียง 1").getByText("1/2 Filter").waitFor();
  await field("เปิดใช้Compressor").click();
  await strip("เสียง 1").getByText("2 Filter", { exact: true }).waitFor();
  await button("คืนค่าเริ่มต้นทั้งหมดของCompressor").click();
  await reads("ThresholdของCompressor (dB)", -18);
  await button("ลบCompressor").click();
  await button("ลบEqualizer").click();
  await lists();
});

test("six built-in presets, and your own can be saved, renamed and deleted", async () => {
  const presets = page.locator("section[aria-label='Preset เสียง']");
  const chain = () =>
    page.evaluate(async () => {
      const { project } = await window.__TAURI_INTERNALS__.invoke("session_view");
      return project.tracks.flatMap((t) => t.filters.map((f) => f.id)).join();
    });
  for (const name of ["Voice Clear", "Voice Gaming", "Podcast", "Streaming", "Noise Reduction", "Music Enhancement"]) {
    // ทุกครั้งที่ใช้ Preset ได้ Filter id ใหม่ จำนวนอย่างเดียวบอกไม่ได้ว่าหน้าจอเปลี่ยนแล้ว
    const [before, old] = [await chain(), await names()];
    await button(name, presets).click();
    await waitFor(async () => (await chain()) !== before, name);
    await waitFor(async () => (await names()).join() !== old.join(), `${name} is shown`);
  }
  const music = await names();
  await field("แทน Filter เดิม", presets).uncheck();
  await button("Noise Reduction", presets).click();
  await waitFor(async () => (await names()).length > music.length, "added after the old ones");
  await undo();
  await lists(...music);
  await field("แทน Filter เดิม", presets).check();

  await button("บันทึกเป็น Preset", presets).click();
  const dialog = page.getByRole("dialog");
  await field("ชื่อ Preset", dialog).fill("เสียงห้องฉัน");
  await button("บันทึก Preset", dialog).click();
  await button("เสียงห้องฉัน", presets).waitFor();
  await button("เปลี่ยนชื่อ Preset เสียงห้องฉัน").click();
  await field("ชื่อ Preset", dialog).fill("ห้องอัด");
  await button("เปลี่ยนชื่อ", dialog).click();
  await button("ห้องอัด", presets).waitFor();

  // ใช้กับ Master ได้ด้วย
  await strip("Master").getByRole("button", { name: "Master", exact: true }).click();
  await page.getByRole("heading", { name: "Filter ของ Master" }).waitFor();
  await lists();
  await button("ห้องอัด", presets).click();
  await lists(...music);
  await button("ลบ Preset ห้องอัด").click();
  await button("ลบ Preset นี้", dialog).click();
  await waitFor(async () => (await button("ห้องอัด", presets).count()) === 0, "deleted");
  await lists(...music);
});

test("filters play while being heard, and a locked track cannot be changed", async () => {
  await blur();
  await page.keyboard.press("Home");
  await page.keyboard.press("Space");
  await waitFor(async () => (await meter("Master"))[0] > -55, "sound through the filters");
  await page.keyboard.press("Space");
  await strip("เสียง 1").getByRole("button", { name: "เสียง 1", exact: true }).click();
  await button("ล็อก เสียง 1").click();
  await panel().getByRole("note").waitFor();
  assert.ok(await field("เพิ่ม Filter").isDisabled());
  assert.ok(await field("Volume ของ เสียง 1").isDisabled());
  await button("ล็อก เสียง 1").click();
  await waitFor(async () => !(await field("เพิ่ม Filter").isDisabled()), "unlocked");
});

test("clip volume with keyframes, and crossfades that follow the picture", async () => {
  await page.keyboard.press("Home");
  await lane("เสียง 1").nth(0).click({ position: { x: 60, y: 12 } });
  await type("ระดับเสียงคลิป (dB)", -6);
  await button("Keyframe ของระดับเสียงคลิป").click();
  await waitFor(async () => (await lane("เสียง 1").nth(0).locator("[data-keyframe]").count()) === 1, "a mark on the sound clip");
  await undo();
  await undo();
  await reads("ระดับเสียงคลิป (dB)", 0);

  await page.keyboard.press("Control+Digit1");
  const sounds = () => page.locator("[data-sound-transition]").evaluateAll((all) => all.map((m) => m.dataset.soundTransition));
  await clipTab(page, "ภาพ");
  await field("ความเร็วคลิป (%)").waitFor();
  assert.equal(await field("ตัดขอบซ้าย (%)").isVisible(), false, "cropping is folded away");
  await page.getByText("ตัดขอบ", { exact: true }).click();
  await field("ตัดขอบซ้าย (%)").waitFor();
  await shot("clip-visual");
  await clipTab(page, "เอฟเฟกต์");
  await field("Transition ท้ายคลิป").selectOption("wipe");
  await waitFor(async () => (await sounds()).join() === "crossDissolve", "the sound crossfades too");
  await clipTab(page, "เสียง");
  await field("Transition ท้ายเสียง").scrollIntoViewIfNeeded();
  assert.deepEqual(await field("Transition ท้ายเสียง").locator("option").allTextContents(), ["ไม่มี", "Crossfade", "Fade Out"]);
  await shot("audio-crossfade");
  await field("Transition ท้ายเสียง").selectOption("");
  await waitFor(async () => (await sounds()).length === 0, "only the sound cuts");
  assert.equal(await page.locator("[data-transition=wipe]").count(), 1);
  await undo();
  await waitFor(async () => (await sounds()).length === 1, "crossfade is back");
});

test("everything survives saving, and a file from the previous version opens unchanged", async () => {
  answerDialog(project);
  await blur();
  await page.keyboard.press("Control+S");
  await page.getByText("บันทึกแล้ว").waitFor();
  const saved = JSON.parse(readFileSync(project, "utf8"));
  assert.equal(saved.schemaVersion, 11);
  const text = JSON.stringify(saved);
  assert.ok(text.includes('"master"') && text.includes('"compressor"'));
  // ไฟล์แบบ v6: ไม่มีค่าใหม่ใด ๆ
  const old = join(work, "รุ่นก่อน.veproj");
  writeFileSync(old, JSON.stringify(saved, (key, v) => {
    if (["master", "filters", "pan", "inputDb", "volume", "transitions"].includes(key)) return undefined;
    return key === "schemaVersion" ? 6 : v;
  }));
  await page.keyboard.press("Control+Digit5");
  const filters = await names();
  assert.ok(filters.length > 1);
  await button("หน้าแรก").click();
  answerDialog(old);
  await button("เปิดโปรเจกต์").click();
  await strip("เสียง 1").waitFor();
  await lists();
  assert.equal(await lane("เสียง 1").count(), 2);
  await button("หน้าแรก").click();
  await page.getByRole("button", { name: /^เสียง/ }).first().click();
  await lists(...filters);
});
