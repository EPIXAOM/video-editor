// อัดเสียงพากย์ด้วยไมค์จำลอง (เสียงความถี่เดียว) ไม่เปิดไมค์จริงของเครื่อง
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { readdirSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, dropFiles, ffmpeg, launch, openPreferences, resetWork, work } from "./driver.mjs";

process.env.VE_TEST_MIC = "1";
let app;
let page;
const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const dialog = () => page.getByRole("dialog", { name: "อัดเสียงพากย์" });
const shot = (name) => process.env.VE_SHOTS && page.screenshot({ path: join(process.env.VE_SHOTS, `${name}.png`) });
const project = async () => (await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("session_view"))).project;
const voices = async () => (await project()).tracks.filter((t) => t.name.startsWith("เสียงพากย์"));
const raw = () => readdirSync(join(work, "data", "voice-recording"));

async function waitFor(check, what) {
  for (let i = 0; i < 200; i++) {
    if (await check()) return;
    await page.waitForTimeout(50);
  }
  await shot("fail");
  assert.fail(what);
}

before(async () => {
  resetWork();
  const path = join(work, "ต้นฉบับ.mp4");
  execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=3", "-f", "lavfi", "-i", "sine=300:r=48000:d=3", "-c:v", "libopenh264", path]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [path]);
  await page.getByText("เพิ่ม 1 ไฟล์").waitFor();
  await page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button").first().dblclick();
  await page.locator("[role=option][data-start]").first().waitFor();
  answerDialog(join(work, "งาน.veproj"));
  await page.keyboard.press("Control+S");
  await page.getByText("บันทึกแล้ว").waitFor();
  await page.keyboard.press("Home");
});
after(() => app?.crash());

test("filters for voice-over are prepared in the settings", async () => {
  const settings = await openPreferences(page, "เสียงพากย์");
  const chain = settings.getByRole("region", { name: "Filter เสียงพากย์" });
  await settings.getByLabel("นับถอยหลังก่อนอัด").selectOption("0");
  assert.equal(await chain.isVisible(), false, "filters are folded away");
  await shot("settings-voice");
  await settings.getByText("Filter เสียงพากย์", { exact: true }).click();
  await button("Voice Clear", chain).click();
  await waitFor(async () => (await chain.locator("ol > li").count()) > 2, "preset is applied");
  const count = await chain.locator("ol > li").count();
  await chain.getByLabel("เพิ่ม Filter").selectOption("gain");
  await waitFor(async () => (await chain.locator("ol > li").count()) === count + 1, "one more filter");
  const gain = chain.locator("ol > li").last();
  const amount = gain.getByRole("spinbutton").first();
  await amount.fill("-6");
  await amount.press("Enter");
  await button("ย้ายGainขึ้น", gain).click().catch(async () => gain.getByRole("button", { name: /^ย้าย.*ขึ้น$/ }).click());
  await gain.scrollIntoViewIfNeeded();
  await shot("voice-settings");
  const saved = await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("preferences"));
  await waitFor(async () => {
    const { voice } = await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("preferences"));
    const kinds = voice.filters.map((f) => f.kind);
    return voice.filters.length === count + 1 && kinds.at(-2) === "gain" && Object.values(voice.filters.at(-2).params).includes(-6);
  }, `saved in order: ${JSON.stringify(saved.voice)}`);
  await settings.getByText(/^Filter เสียงพากย์ \(/).click();
  await settings.getByRole("tab", { name: "ทั่วไป" }).click();
  await button("ปิด", settings).click();
});

test("a take lands where recording began, on a new track with those filters", async () => {
  for (let i = 0; i < 15; i++) await page.keyboard.press("ArrowRight");
  await page.keyboard.press("r");
  await dialog().waitFor();
  // ปุ่มในหน้าต่างอัดเสียงพาไปที่ Filter โดยตรง
  const settings = page.getByRole("dialog", { name: "ตั้งค่าโปรแกรม" });
  await page.getByRole("button", { name: "ตั้ง Filter ล่วงหน้า" }).click();
  await settings.getByRole("region", { name: "Filter เสียงพากย์" }).waitFor();
  await button("ปิด", settings).click();
  await waitFor(async () => Number(await dialog().getByRole("meter").getAttribute("aria-valuenow")) > -20, "the meter moves");
  await shot("voice-ready");
  await button("เริ่มอัด", dialog()).click();
  await dialog().getByText("กำลังอัด").waitFor();
  await page.waitForTimeout(1500);
  await shot("voice-recording");
  await page.keyboard.press("Space");
  await dialog().getByText("อัดแล้ว").waitFor();
  const [track, ...others] = await voices();
  assert.equal(others.length, 0);
  const [clip] = track.clips;
  const wanted = (await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("preferences"))).voice.filters.map((f) => f.kind);
  assert.deepEqual(track.filters.map((f) => f.kind), wanted);
  assert.equal(clip.start, 15);
  assert.ok(clip.duration >= 40 && clip.duration <= 75, `${clip.duration} frames`);
  // ช่วงก่อนที่ภาพเริ่มเล่นถูกข้าม แต่ยังอยู่ในไฟล์
  assert.ok(clip.sourceIn > 0 && clip.sourceIn < 705_600_000, String(clip.sourceIn));
  const media = (await project()).media.find((m) => m.id === clip.mediaId);
  assert.ok(media.path.includes("งาน.assets\\voice\\"), media.path);
  // ไฟล์เป็นเสียงดิบของไมค์ (ยอด -6 dB) ไม่ผ่าน Filter
  const { stderr } = spawnSync(ffmpeg, ["-i", media.path, "-af", "volumedetect", "-f", "null", "-"], { encoding: "utf8" });
  assert.match(stderr, /max_volume: -6\.0 dB/);
  assert.deepEqual(raw(), [], "the raw take is removed");
});

test("the next take reuses the track, and an occupied place gets a new one with the same filters", async () => {
  await button("เริ่มอัด", dialog()).click();
  await dialog().getByText("กำลังอัด").waitFor();
  await page.waitForTimeout(400);
  await page.keyboard.press("Escape");
  await waitFor(async () => (await voices()).length === 2, "second track");
  const [first, second] = await voices();
  assert.deepEqual(second.filters.map((f) => f.kind), first.filters.map((f) => f.kind));
  await dialog().getByText("อัดแล้ว").waitFor();
  await button("ทิ้งที่เพิ่งอัด", dialog()).click();
  await waitFor(async () => (await voices()).length === 1, "undone in one step");
});

test("throwing a take away changes nothing, and recording continues past the end", async () => {
  const before = JSON.stringify(await project());
  await button("เริ่มอัด", dialog()).click();
  await dialog().getByText("กำลังอัด").waitFor();
  await page.waitForTimeout(300);
  await button("ทิ้ง", dialog()).click();
  await dialog().getByText("ทิ้งเสียงที่อัดแล้ว").waitFor();
  assert.equal(JSON.stringify(await project()), before);
  await waitFor(() => raw().length === 0, "the raw take is removed");
  await button("ปิด", dialog()).click();
  await page.keyboard.press("End");
  await page.keyboard.press("r");
  await button("เริ่มอัด", dialog()).click();
  await dialog().getByText("กำลังอัด").waitFor();
  await page.waitForTimeout(600);
  await page.keyboard.press("Space");
  await waitFor(() => dialog().getByText("อัดแล้ว").isVisible(), "recorded past the end");
  const clips = (await voices()).flatMap((t) => t.clips);
  assert.equal(clips.length, 2);
  assert.ok(clips.some((c) => c.start >= 90 && c.duration >= 15), JSON.stringify(clips.map((c) => [c.start, c.duration])));
  await page.keyboard.press("Escape");
  await dialog().waitFor({ state: "detached" });
});
