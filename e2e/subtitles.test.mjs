// คำบรรยาย: เพิ่มที่ Playhead แก้ในรายการ นำเข้าและส่งออก SRT
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

let app;
let page;
const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const panel = () => page.getByRole("region", { name: "คำบรรยาย" });
const rows = () => panel().locator("li[data-cue]");
const shot = (name) => process.env.VE_SHOTS && page.screenshot({ path: join(process.env.VE_SHOTS, `${name}.png`) });
const project = async () => (await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("session_view"))).project;
const tracks = async () => (await project()).tracks.filter((t) => t.subtitles);
const cues = async (index = 0) => (await tracks())[index]?.clips.map((c) => [c.start, c.duration, c.text.content]) ?? [];

async function waitFor(check, what) {
  for (let i = 0; i < 200; i++) {
    if (await check()) return;
    await page.waitForTimeout(50);
  }
  await shot("fail");
  assert.fail(what);
}
const same = (wanted, index = 0) => waitFor(async () => JSON.stringify(await cues(index)) === JSON.stringify(wanted), `cues = ${JSON.stringify(wanted)}`);

before(async () => {
  resetWork();
  const path = join(work, "ต้นฉบับ.mp4");
  execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", "color=0x335577:s=1280x720:r=30:d=10", "-c:v", "libopenh264", path]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [path]);
  await page.getByText("เพิ่ม 1 ไฟล์").waitFor();
  await page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button").first().dblclick();
  await page.locator("[role=option][data-start]").first().waitFor();
  await page.keyboard.press("Home");
});
after(() => app?.crash());

test("a line is added at the playhead and typed straight away", async () => {
  await page.keyboard.press("Shift+T");
  await rows().first().waitFor();
  await waitFor(() => page.evaluate(() => document.activeElement?.getAttribute("aria-label") === "คำบรรยาย"), "ready to type");
  await page.keyboard.type("สวัสดีครับ");
  await same([[0, 90, "สวัสดีครับ"]]);
  await page.keyboard.press("Escape");

  // ที่เดิมมีบรรทัดอยู่แล้ว จึงเปิดบรรทัดนั้นแทน
  await button("เพิ่มคำบรรยายที่ Playhead", panel()).click();
  await page.getByText("ตรงนี้มีคำบรรยายอยู่แล้ว").waitFor();
  assert.equal((await cues()).length, 1);
  await page.keyboard.press("Escape");
});

test("times are editable, and new lines copy the style of the line before", async () => {
  const first = rows().first();
  await first.getByLabel("เวลาจบ").fill("2:00");
  await first.getByLabel("เวลาจบ").press("Enter");
  await same([[0, 60, "สวัสดีครับ"]]);
  await first.click({ position: { x: 5, y: 80 } });
  const colour = page.getByRole("region", { name: "ข้อความ", exact: true }).getByLabel("สีตัวอักษร").first();
  await colour.evaluate((input) => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(input, "#ffee00");
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
  });
  await waitFor(async () => (await tracks())[0].clips[0].text.color.toLowerCase() === "#ffee00", "colour");
  await page.keyboard.press("Escape");
  const box = await page.getByTestId("ruler").boundingBox();
  const scale = await page.locator("[role=option][data-start='0']").first().evaluate((e) => e.getBoundingClientRect().width / 60);
  const visual = await page.locator("[role=option][data-start='0']").first().boundingBox();
  await page.mouse.click(visual.x + 90 * scale, box.y + 10);
  await button("เพิ่มคำบรรยายที่ Playhead", panel()).click();
  await waitFor(async () => (await cues()).length === 2, "second line");
  const [, second] = (await tracks())[0].clips;
  assert.equal(second.text.color.toLowerCase(), "#ffee00");
  assert.ok(Math.abs(second.start - 90) <= 1, String(second.start));
  await shot("subtitles");
});

test("SRT is imported on its own track, written back the same, and one style can be shared", async () => {
  const srt = join(work, "ซับ.srt");
  const text = "1\r\n00:00:01,000 --> 00:00:02,500\r\nบรรทัดหนึ่ง\r\nต่อบรรทัด\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\nน้ำที่ปู่ซื้อ\r\n\r\n";
  writeFileSync(srt, text);
  answerDialog(srt);
  await button("นำเข้าคำบรรยาย SRT หรือ WebVTT", panel()).click();
  await page.getByText("นำเข้าคำบรรยาย 2 บรรทัด").waitFor();
  await same([[30, 45, "บรรทัดหนึ่ง\nต่อบรรทัด"], [90, 30, "น้ำที่ปู่ซื้อ"]], 1);
  assert.equal(await rows().count(), 2);
  const copy = join(work, "ออก.srt");
  answerDialog(copy);
  await button("ส่งออก SRT", panel()).click();
  await page.getByText("ส่งออกคำบรรยายแล้วที่").waitFor();
  assert.equal(readFileSync(copy, "utf8"), text);

  await rows().first().click({ position: { x: 5, y: 80 } });
  // ช่องสีต้องไม่ค้างค่าของคลิปที่เลือกก่อนหน้า
  assert.equal(await page.getByRole("region", { name: "ข้อความ", exact: true }).getByLabel("สีตัวอักษร").first().inputValue(), "#ffffff");
  await page.getByRole("button", { name: "ตัวเอียง", exact: true }).click();
  await waitFor(async () => (await tracks())[1].clips[0].text.italic, "italic");
  assert.equal((await tracks())[1].clips[1].text.italic, false);
  await button("ใช้รูปแบบนี้ทุกบรรทัด", panel()).click();
  await waitFor(async () => (await tracks())[1].clips[1].text.italic, "shared");
  assert.equal((await tracks())[1].clips[1].text.content, "น้ำที่ปู่ซื้อ");
  await page.waitForTimeout(700);
  await shot("subtitles-imported");
});

test("a file without subtitles is explained", async () => {
  const bad = join(work, "ผิด.srt");
  writeFileSync(bad, "ไม่ใช่คำบรรยาย");
  answerDialog(bad);
  await button("นำเข้าคำบรรยาย SRT หรือ WebVTT", panel()).click();
  await page.getByText("ไม่พบคำบรรยายในไฟล์นี้").waitFor();
  assert.equal((await tracks()).length, 2);
});

test("a film's worth of lines stays usable", async () => {
  const time = (ms) => new Date(ms).toISOString().slice(11, 23).replace(".", ",");
  const lines = Array.from({ length: 2000 }, (_, i) => `${i + 1}\n${time(i * 3000)} --> ${time(i * 3000 + 2500)}\nบรรทัดที่ ${i + 1}\n`);
  const long = join(work, "ยาว.srt");
  writeFileSync(long, lines.join("\n"));
  answerDialog(long);
  const started = Date.now();
  await button("นำเข้าคำบรรยาย SRT หรือ WebVTT", panel()).click();
  await page.getByText("นำเข้าคำบรรยาย 2000 บรรทัด").waitFor();
  const took = Date.now() - started;
  assert.ok((await rows().count()) < 40, "only visible rows are drawn");
  await rows().first().getByLabel("คำบรรยาย").fill("แก้แล้ว");
  const typed = Date.now();
  await waitFor(async () => (await cues(2))[0][2] === "แก้แล้ว", "edited");
  console.log(`import ${took} ms, edit ${Date.now() - typed} ms`);
  assert.ok(took < 5000, `${took} ms`);
});
