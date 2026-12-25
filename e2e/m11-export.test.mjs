// M11: ส่งออกเต็มรูปแบบในโปรแกรมจริง: ค่าที่ใช้ร่วมกันไม่ได้ Preset ทุกแบบ ชนิดไฟล์ และการจัดการ Preset
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const out = join(work, "ผลงาน");
let app;
let page;
const dialog = () => page.getByRole("dialog", { name: "ส่งออก", exact: true });
const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const field = (name) => dialog().getByLabel(name, { exact: true });
const shot = (name) => process.env.VE_SHOTS && page.screenshot({ path: join(process.env.VE_SHOTS, `${name}.png`) });
const probe = (file) =>
  JSON.parse(execFileSync(ffmpeg.replace("ffmpeg.exe", "ffprobe.exe"), ["-v", "error", "-show_streams", "-of", "json", file])).streams;
/** ข้อความของตัวเลือก และถูกปิดหรือไม่ */
const option = (name, value) =>
  field(name).evaluate((s, value) => {
    const o = [...s.options].find((o) => o.value === value);
    return { text: o.textContent, disabled: o.disabled };
  }, value);

async function waitFor(check, what) {
  for (let i = 0; i < 200; i++) {
    if (await check()) return;
    await page.waitForTimeout(50);
  }
  await shot("fail");
  assert.fail(what);
}
const reads = (name, value) => waitFor(async () => (await field(name).inputValue()) === value, `${name} = ${value}`);
async function pick(name, value) {
  await field(name).selectOption(value);
  await reads(name, value);
}
async function exportTo(name) {
  const file = join(out, name);
  answerDialog(file);
  await button("เลือกที่บันทึกแล้วส่งออก").click();
  await page.getByRole("heading", { name: "ส่งออกเสร็จแล้ว" }).waitFor({ timeout: 90_000 });
  await button("ปิด").click();
  await page.keyboard.press("Control+E");
  await dialog().waitFor();
  return file;
}

before(async () => {
  resetWork();
  mkdirSync(out);
  const path = join(work, "ต้นฉบับ.mp4");
  execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30:d=1", "-f", "lavfi", "-i", "sine=440:r=48000:d=1", "-c:v", "libopenh264", "-b:v", "6M", path]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [path]);
  await page.getByText("เพิ่ม 1 ไฟล์").waitFor();
  await page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button").first().dblclick();
  await page.locator("[role=option][data-start]").first().waitFor();
  await page.keyboard.press("Control+E");
  await waitFor(() => button("เลือกที่บันทึกแล้วส่งออก").isEnabled(), "encoders are checked");
});
after(() => app?.crash());

test("values that cannot be combined are switched off and say why", async () => {
  await dialog().getByText("ตั้งค่าละเอียด").click();
  await shot("export-all");
  // ผู้ใช้เห็นเสมอว่า Quick Sync ยังไม่ได้ทดสอบ
  assert.match((await option("เข้ารหัสด้วย", "quickSync")).text, /ยังไม่ได้ทดสอบ/);
  assert.deepEqual(await option("Pixel format", "true"), { text: "10-bit 4:2:0 · เครื่องเล่นส่วนใหญ่ไม่เล่น H.264 แบบ 10-bit", disabled: true });
  const pcm = await option("Codec เสียง", "pcm");
  assert.ok(pcm.disabled && pcm.text.includes("ใน MP4"), pcm.text);

  await pick("ไฟล์", "mov");
  assert.deepEqual(await option("Codec ภาพ", "AV1").then((o) => o.disabled), true);
  assert.equal((await option("Codec เสียง", "pcm")).disabled, false);
  await pick("Codec เสียง", "pcm");
  await waitFor(() => field("Bitrate เสียง").isDisabled(), "PCM has no bitrate");
  await dialog().getByText("PCM เก็บเสียงครบ จึงไม่มี Bitrate ให้ตั้ง").waitFor();

  // เปลี่ยนค่าหลักแล้วค่าที่ขึ้นกับมันถูกเปลี่ยนให้ พร้อมบอกเหตุผล ไม่เปลี่ยนเงียบ ๆ
  await pick("ไฟล์", "mp4");
  await reads("Codec เสียง", "aac");
  await dialog().getByRole("list", { name: "ค่าที่เปลี่ยนให้" }).getByText(/Codec เสียง: ใช้ AAC แทน PCM/).waitFor();
  await shot("export-adjusted");
  // กลับไปแล้วได้ค่าที่เลือกไว้คืน
  await pick("ไฟล์", "mov");
  await reads("Codec เสียง", "pcm");
  assert.equal(await dialog().getByRole("list", { name: "ค่าที่เปลี่ยนให้" }).count(), 0);
});

test("MOV with PCM, a custom bitrate and another frame rate", async () => {
  await pick("Frame rate", JSON.stringify({ den: 1, num: 60 }));
  await dialog().getByText(/บางเฟรมจะซ้ำ/).waitFor();
  await pick("คุณภาพ", "custom");
  await field("Bitrate ภาพ (Mbps)").fill("3");
  await field("Bitrate ภาพ (Mbps)").press("Enter");
  await dialog().getByText(/ภาพ 3\.0 Mbps/).waitFor();
  // ไม่มีนามสกุลหรือเป็นของชนิดอื่น ต้องได้ .mov
  await exportTo("งาน.mp4");
  assert.ok(!existsSync(join(out, "งาน.mp4")));
  const [video, audio] = probe(join(out, "งาน.mov"));
  assert.equal(`${video.codec_name} ${video.r_frame_rate} ${video.nb_frames}`, "h264 60/1 60");
  assert.equal(audio.codec_name, "pcm_s24le");
});

test("MKV with AV1 and Opus", async () => {
  await pick("ไฟล์", "mkv");
  await pick("Codec ภาพ", "AV1");
  await pick("Codec เสียง", "opus");
  const [video, audio] = probe(await exportTo("งาน.mkv"));
  assert.equal(`${video.codec_name} ${audio.codec_name}`, "av1 opus");
});

test("every built-in preset exports", async () => {
  const names = await field("Preset").evaluate((s) => [...s.querySelectorAll("optgroup[label='มากับโปรแกรม'] option")].map((o) => o.value));
  assert.equal(names.length, 9);
  const wanted = {
    "YouTube 1080p": "h264 1080", "YouTube 1440p": "h264 1440", "YouTube 4K": "h264 2160",
    "H.265 คุณภาพสูง": "hevc 1080", "H.265 ไฟล์เล็ก": "hevc 1080", "H.264 เปิดได้ทุกเครื่อง": "h264 1080",
  };
  for (const [name, expected] of Object.entries(wanted)) {
    await pick("Preset", name);
    await reads("ไฟล์", "mp4");
    const [video] = probe(await exportTo(`${name}.mp4`));
    assert.equal(`${video.codec_name} ${video.height}`, expected, name);
  }
  // กำหนดเองคือแก้ต่อจากค่าที่เห็นอยู่
  await pick("Preset", "กำหนดเอง");
  await reads("คุณภาพ", "medium");
  await exportTo("กำหนดเอง.mp4");
});

test("presets are saved, renamed, copied, written, imported and deleted", async () => {
  const names = () => field("Preset").evaluate((s) => [...s.querySelectorAll("optgroup[label='ของฉัน'] option")].map((o) => o.textContent));
  const current = () => field("Preset").evaluate((s) => s.selectedOptions[0].textContent);
  await pick("Preset", "YouTube 4K");
  assert.ok(await button("ลบ Preset").isDisabled(), "built-in presets stay");
  await pick("Codec ภาพ", "H.265");
  await reads("Preset", "กำหนดเอง");
  await button("บันทึกค่าเป็น Preset").click();
  await page.getByRole("textbox", { name: "ชื่อ Preset" }).fill("งานช่อง");
  await shot("export-save-preset");
  await button("บันทึก Preset").click();
  await dialog().getByText("บันทึก Preset “งานช่อง” แล้ว").waitFor();
  assert.equal(await current(), "งานช่อง");
  await button("เปลี่ยนชื่อ Preset").click();
  await page.getByRole("textbox", { name: "ชื่อ Preset" }).fill("รายการ 4K");
  await button("เปลี่ยนชื่อ").click();
  await waitFor(async () => (await current()) === "รายการ 4K", "renamed");
  await button("ทำสำเนา Preset").click();
  await dialog().getByText("ทำสำเนาเป็น “รายการ 4K (2)” แล้ว").waitFor();

  const file = join(work, "รายการ.veout");
  answerDialog(file);
  await button("เก็บ Preset เป็นไฟล์").click();
  await dialog().getByText(`เก็บ Preset เป็นไฟล์แล้วที่ ${file}`).waitFor();
  assert.equal(JSON.parse(readFileSync(file, "utf8")).options.codec, "H.265");
  await button("ลบ Preset").click();
  await button("ลบ Preset นี้").click();
  await dialog().getByText("ลบ Preset “รายการ 4K (2)” แล้ว").waitFor();
  assert.deepEqual(await names(), ["รายการ 4K"]);
  await pick("Preset", "H.265 ไฟล์เล็ก");
  answerDialog(file);
  await button("นำเข้า Preset จากไฟล์").click();
  await dialog().getByText(/นำเข้า Preset “รายการ 4K \(2\)” แล้ว/).waitFor();
  await reads("ขนาดภาพ", "2160");
  await shot("export-own-preset");

  writeFileSync(file, "ไม่ใช่ Preset");
  await button("นำเข้า Preset จากไฟล์").click();
  await dialog().getByRole("alert").getByText(/ใช้ Preset นี้ไม่ได้/).waitFor();
  assert.equal((await names()).length, 2);
});
