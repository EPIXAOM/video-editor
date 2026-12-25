// M7: Preset ของ Effect บันทึก ใช้ เปลี่ยนชื่อ ทำสำเนา ส่งออก นำเข้า ลบ และไฟล์เสีย
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const file = join(work, "ฝัน.vefx");
let app;
let page;
const button = (name) => page.getByRole("button", { name, exact: true });
const clips = () => page.getByRole("listbox", { name: "ภาพ 1", exact: true }).getByRole("option");
const field = (name) => page.getByLabel(name, { exact: true });
const cards = () => page.locator("section[aria-label='เอฟเฟกต์'] li").evaluateAll((all) => all.map((li) => li.getAttribute("aria-label")));
const names = () => page.locator("section[aria-label='รายการเอฟเฟกต์'] li").evaluateAll((all) => all.map((li) => li.getAttribute("aria-label").replace("Preset ", "")));

async function waitFor(check, what) {
  for (let i = 0; i < 100; i++) {
    if (await check()) return;
    await page.waitForTimeout(50);
  }
  assert.fail(what);
}
const namesAre = (...expected) => waitFor(async () => JSON.stringify(await names()) === JSON.stringify(expected), `presets ${expected}`);
async function typeName(name, submit) {
  await page.getByLabel("ชื่อ Preset", { exact: true }).fill(name);
  await button(submit).click();
}

before(async () => {
  resetWork();
  const path = join(work, "ภาพ.mp4");
  execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=2", "-c:v", "libopenh264", "-b:v", "4M", path]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [path]);
  await page.getByText("เพิ่ม 1 ไฟล์").waitFor();
  for (const n of [1, 2]) {
    await page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button").first().dblclick();
    await waitFor(async () => (await clips().count()) === n, `clip ${n}`);
  }
  await page.evaluate(() => document.activeElement?.blur());
  await page.keyboard.press("Shift+KeyZ");
  await page.getByRole("tab", { name: "Effects", exact: true }).click();
  await page.getByRole("tab", { name: "Timeline", exact: true }).click();
});
after(() => app?.crash());

test("items explain themselves until a clip is chosen, then a click adds the effect", async () => {
  await page.keyboard.press("Home");
  await page.getByRole("listbox", { name: "เสียง 1", exact: true }).click({ position: { x: 200, y: 20 } });
  await page.getByText("เลือกคลิปภาพบน Timeline ก่อน จึงใส่ได้").waitFor();
  assert.ok(await button("ใส่ เบลอ").isDisabled());
  await clips().nth(0).click({ position: { x: 60, y: 40 } });
  await button("ใส่ เบลอ").click();
  await waitFor(async () => (await cards()).length === 1, "blur added");
  await button("ใส่ เพิ่มความคม").click();
  await waitFor(async () => (await cards()).length === 2, "sharpen added");
  await field("รัศมีของเบลอ (px)").fill("33");
  await field("รัศมีของเบลอ (px)").press("Enter");
  await button("Keyframe ของรัศมีของเบลอ").click();
  await waitFor(async () => (await button("Keyframe ของรัศมีของเบลอ").getAttribute("aria-pressed")) === "true", "keyframe");
});

test("a preset saved from one clip gives another clip the same effects", async () => {
  await page.getByRole("tab", { name: "Preset", exact: true }).click();
  await button("บันทึกจากคลิปนี้").click();
  await typeName("ฝัน", "บันทึก Preset");
  await namesAre("ฝัน");
  await clips().nth(1).click({ position: { x: 60, y: 40 } });
  await waitFor(async () => (await cards()).length === 0, "second clip is plain");
  await button("ใช้ Preset ฝัน").click();
  await waitFor(async () => (await cards()).join() === "Effect เบลอ,Effect เพิ่มความคม", "same chain");
  assert.equal(await field("รัศมีของเบลอ (px)").inputValue(), "33");
  // ใช้ซ้ำแบบแทนที่ไม่เพิ่มจำนวน แบบต่อท้ายเพิ่ม
  await button("ใช้ Preset ฝัน").click();
  await page.waitForTimeout(300);
  assert.equal((await cards()).length, 2);
  await page.getByLabel("แทนที่ Effect เดิมของคลิป").click();
  await button("ใช้ Preset ฝัน").click();
  await waitFor(async () => (await cards()).length === 4, "appended");
});

test("presets are renamed, copied, exported, deleted and imported", async () => {
  await button("ทำสำเนา Preset ฝัน").click();
  await namesAre("ฝัน", "ฝัน (2)");
  await button("เปลี่ยนชื่อ Preset ฝัน (2)").click();
  await typeName("คมชัด", "เปลี่ยนชื่อ");
  await namesAre("คมชัด", "ฝัน");
  answerDialog(file);
  await button("ส่งออก Preset ฝัน").click();
  await page.getByText(`ส่งออก Preset แล้วที่ ${file}`).waitFor();
  assert.ok(existsSync(file));
  await button("ลบ Preset ฝัน").click();
  await button("ลบ Preset นี้").click();
  await namesAre("คมชัด");
  answerDialog(file);
  await button("นำเข้าไฟล์").click();
  await namesAre("คมชัด", "ฝัน");
  const { effects } = JSON.parse(readFileSync(file, "utf8"));
  assert.equal(effects[0].params.radius.keyframes.length, 1, "keyframe kept in the file");
});

test("broken preset files give a clear message and change nothing", async () => {
  const good = readFileSync(file, "utf8");
  const cases = [
    ["ครึ่งไฟล์", good.slice(0, good.length / 2), "ใช้ Preset นี้ไม่ได้"],
    ["ไม่ใช่ข้อความ", Buffer.alloc(5000, 0xfe), "ใช้ Preset นี้ไม่ได้"],
    ["ค่าเกินช่วง", good.replace("33", "99999"), "ใช้ Preset นี้ไม่ได้"],
    ["รุ่นใหม่", good.replace('"version": 1', '"version": 9'), "Preset นี้สร้างจากโปรแกรมเวอร์ชันใหม่กว่า"],
  ];
  for (const [name, content, message] of cases) {
    const path = join(work, `${name}.vefx`);
    writeFileSync(path, content);
    answerDialog(path);
    await button("นำเข้าไฟล์").click();
    await page.getByRole("alert").getByText(message).waitFor();
    await namesAre("คมชัด", "ฝัน");
  }
  // โปรแกรมยังทำงานต่อได้
  await button("ใช้ Preset คมชัด").click();
  await waitFor(async () => (await cards()).length === 6, "still works");
});
