// ตัด รวม แล้วส่งออกผ่านหน้าจอจริง และอ่านไฟล์ที่ได้กลับมาตรวจ
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { answerDialog, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const media = join(work, "สื่อ");
const out = join(work, "ผลงาน");
const numbered = join(media, "เลขเฟรม.mp4");
const picture = join(media, "ภาพ.png");
let app;
let page;

const button = (name) => page.getByRole("button", { name, exact: true });
const dialog = () => page.getByRole("dialog");
const tile = (name) => page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button", { hasText: name });
const press = async (key, times) => {
  for (let i = 0; i < times; i++) await page.keyboard.press(key);
};
const field = (name) => dialog().getByLabel(name, { exact: true });

/** หมายเลขที่ฝังไว้ของทุกเฟรมในไฟล์ */
function numbersIn(file) {
  const raw = execFileSync(
    ffmpeg,
    ["-v", "error", "-i", file, "-vf", "crop=512:32:0:0,format=gray", "-f", "rawvideo", "-"],
    { maxBuffer: 1 << 30 },
  );
  const size = 512 * 32;
  return Array.from({ length: raw.length / size }, (_, f) => {
    let number = 0;
    for (let bit = 0; bit < 16; bit++) if (raw[f * size + 16 * 512 + bit * 32 + 16] > 128) number |= 1 << bit;
    return number;
  });
}
const range = (from, to) => Array.from({ length: to - from }, (_, i) => from + i);
const probe = (file) =>
  JSON.parse(execFileSync(ffmpeg.replace("ffmpeg.exe", "ffprobe.exe"), ["-v", "error", "-show_streams", "-of", "json", file])).streams;

async function openExport() {
  await page.keyboard.press("Control+E");
  // ตรวจ encoder ครั้งแรกใช้เวลาหลายวินาที
  await page.waitForFunction(() => document.querySelector("dialog button[type=submit]")?.disabled === false, null, { timeout: 30_000 });
}
async function exportTo(file) {
  answerDialog(file);
  await button("เลือกที่บันทึกแล้วส่งออก").click();
}

before(async () => {
  resetWork();
  mkdirSync(media);
  mkdirSync(out);
  const id = "geq=lum='16+219*mod(floor(N/pow(2,floor(X/32))),2)':cb=128:cr=128";
  execFileSync(ffmpeg, [
    "-v", "error", "-filter_complex",
    `testsrc2=s=1920x1080:r=30:d=6[bg];nullsrc=s=512x32:r=30:d=6,format=yuv420p,${id}[id];` +
      "[bg][id]overlay=0:0:format=yuv420,format=yuv420p[v];aevalsrc='0.1*sin(2*PI*440*t)':s=48000:d=6[a]",
    "-map", "[v]", "-map", "[a]", "-c:v", "libopenh264", "-b:v", "8M", "-g", "250", numbered,
  ]);
  execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", "color=red:s=100x100", "-frames:v", "1", picture]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [numbered, picture]);
  await page.getByText("เพิ่ม 2 ไฟล์").waitFor();
});
after(() => app?.crash());

test("nothing to export until a clip is on the timeline", async () => {
  assert.ok(await button("ส่งออก").isDisabled());
  await tile("เลขเฟรม").dblclick();
  await page.waitForFunction(() => document.querySelectorAll("[role=option]").length === 2);
  assert.ok(await button("ส่งออก").isEnabled());
});

test("cut, join and export; the file has exactly the chosen frames", async () => {
  await page.keyboard.press("Home");
  await press("ArrowRight", 37);
  await page.keyboard.press("s");
  await press("ArrowRight", 34);
  await page.keyboard.press("s");
  await page.waitForFunction(() => document.querySelectorAll("[role=option]").length === 6);
  await page.getByRole("listbox", { name: "ภาพ 1" }).getByRole("option").nth(1).click();
  await page.keyboard.press("Delete");
  await button("เรียงคลิปให้ชิดกัน").click();
  await openExport();
  await dialog().getByText(/ขนาดไฟล์ประมาณ/).waitFor();
  await page.screenshot({ path: join(work, "export-settings.png") });
  const file = join(out, "ผลงาน สุดท้าย 🎬.mp4");
  await exportTo(file);
  await dialog().getByRole("heading", { name: "ส่งออกเสร็จแล้ว" }).waitFor({ timeout: 60_000 });
  await page.screenshot({ path: join(work, "export-done.png") });
  assert.deepEqual(numbersIn(file), [...range(0, 37), ...range(71, 180)]);
  const [video, audio] = probe(file);
  assert.equal(`${video.codec_name} ${video.width}x${video.height}`, "h264 1920x1080");
  assert.equal(audio.codec_name, "aac");
  assert.deepEqual(readdirSync(out), ["ผลงาน สุดท้าย 🎬.mp4"]);
  await button("ปิด").click();
});

test("size, quality and H.265 are respected", async () => {
  await openExport();
  await field("Codec ภาพ").selectOption("H.265");
  await field("ขนาดภาพ").selectOption({ label: "1280×720" });
  await field("คุณภาพ").selectOption("small");
  // ไม่มีนามสกุลก็ต้องได้ .mp4
  await exportTo(join(out, "เล็ก"));
  await dialog().getByRole("heading", { name: "ส่งออกเสร็จแล้ว" }).waitFor({ timeout: 60_000 });
  const [video] = probe(join(out, "เล็ก.mp4"));
  assert.equal(`${video.codec_name} ${video.width}x${video.height}`, "hevc 1280x720");
  assert.equal(video.nb_frames, "146");
  await button("ปิด").click();
});

test("cancel midway keeps the old file and leaves nothing behind", async () => {
  // ให้ยาวพอที่จะกดยกเลิกทัน
  await tile("เลขเฟรม").click();
  for (let i = 0; i < 12; i++) await page.keyboard.press("e");
  await sleep(300);
  await page.keyboard.press("Shift+Z");
  await page.waitForFunction(() => document.querySelectorAll("[role=option]").length >= 28);
  const file = join(out, "ของเดิม.mp4");
  writeFileSync(file, "งานเดิม");
  await openExport();
  await field("Codec ภาพ").selectOption("H.264");
  await field("คุณภาพ").selectOption("medium");
  await field("ขนาดภาพ").selectOption("null");
  await field("เข้ารหัสด้วย").selectOption("software");
  await exportTo(file);
  await page.waitForFunction(() => /[1-9]\d*%/.test(document.querySelector("dialog").innerText), null, { timeout: 30_000 });
  await dialog().getByText(/เฟรม\/วินาที/).waitFor();
  await page.screenshot({ path: join(work, "export-running.png") });
  assert.ok(readdirSync(out).some((f) => f.includes("partial")), "writes beside the target");
  // ปิดหน้าต่างระหว่างส่งออกต้องไม่ทิ้งงาน
  app.clickClose();
  await dialog().getByText("กำลังส่งออกอยู่ กดยกเลิกการส่งออกก่อนจึงปิดโปรแกรมได้").waitFor();
  await button("ยกเลิกการส่งออก").click();
  await dialog().getByText("ยกเลิกแล้ว ไม่มีไฟล์ถูกสร้างหรือแก้ไข").waitFor();
  assert.equal(await field("คุณภาพ").inputValue(), "medium", "choices are kept");
  assert.equal(readFileSync(file, "utf8"), "งานเดิม");
  assert.ok(!readdirSync(out).some((f) => f.includes("partial")));
  const children = execFileSync("powershell", ["-NoProfile", "-Command",
    `@(Get-CimInstance Win32_Process -Filter 'ParentProcessId=${app.pid}' | Where-Object Name -like 'ff*').Count`]);
  assert.equal(children.toString().trim(), "0", "no ffmpeg left");
});

test("problems are explained and can be corrected in the same window", async () => {
  await exportTo(numbered);
  await dialog().getByText("ชื่อนี้เป็นไฟล์ต้นฉบับที่ใช้อยู่ในโปรเจกต์").waitFor();
  await exportTo(join(work, "ไม่มีโฟลเดอร์นี้", "a.mp4"));
  await dialog().getByText(/เขียนไฟล์ลงใน .* ไม่ได้/).waitFor();
  renameSync(numbered, `${numbered}.moved`);
  await exportTo(join(out, "b.mp4"));
  await dialog().getByText("ไม่พบไฟล์ที่ใช้บน Timeline: เลขเฟรม.mp4").waitFor();
  renameSync(`${numbered}.moved`, numbered);
  assert.ok(!existsSync(join(out, "b.mp4")));
  await page.screenshot({ path: join(work, "export-problem.png") });
  await page.keyboard.press("Escape");
  await sleep(100);
  assert.equal(await dialog().count(), 0);
});

test("closing Windows during an export still cleans up", async () => {
  await openExport();
  await field("เข้ารหัสด้วย").selectOption("software");
  await exportTo(join(out, "ค้าง.mp4"));
  await page.waitForFunction(() => /[1-9]\d*%/.test(document.querySelector("dialog").innerText), null, { timeout: 30_000 });
  // ปิดหน้าต่างโดยไม่ผ่านการถาม เหมือนตอน Windows สั่งปิด
  await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("plugin:window|destroy", { label: "main" })).catch(() => {});
  await app.exited;
  assert.ok(!readdirSync(out).some((f) => f.includes("ค้าง")), readdirSync(out).join());
});
