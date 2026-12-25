// ปรับคีย์ลัด: ถามก่อนย้ายคีย์ที่มีคำสั่งอื่นใช้ ใช้ได้ทันที และจำไว้หลังเปิดโปรแกรมใหม่
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { dropFiles, ffmpeg, launch, openPreferences, resetWork, work } from "./driver.mjs";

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
  await files().first().dblclick();
  await waitRanges("ภาพ 1", [[0, 120]]);
});
after(() => app?.crash());

const dialog = () => page.getByRole("dialog");
const keyButton = (label) => dialog().getByRole("button", { name: `คีย์ของ ${label}`, exact: true });
async function openEditor() {
  await openPreferences(page, "คีย์ลัด");
  await dialog().getByRole("list", { name: "รายการคีย์ลัด" }).waitFor();
}
const close = () => dialog().getByRole("button", { name: "ปิด", exact: true }).click();
const press = async (label, key) => {
  await keyButton(label).click();
  await page.keyboard.press(key);
};
const saved = () => page.evaluate(() => window.__TAURI_INTERNALS__.invoke("preferences")).then((p) => Object.keys(p.shortcuts).sort());
async function keyIs(label, text) {
  for (let i = 0; i < 40 && (await keyButton(label).innerText()) !== text; i++) await page.waitForTimeout(50);
  assert.equal(await keyButton(label).innerText(), text, label);
}
const shot = (name) => process.env.VE_SHOTS && page.screenshot({ path: join(process.env.VE_SHOTS, `${name}.png`) });

test("a key in use is only taken after a yes", async () => {
  await openEditor();
  await shot("settings-shortcuts");
  await press("ตัดที่ Playhead", "KeyF");
  await dialog().getByText("F ใช้กับ เต็มจอ อยู่").waitFor();
  await shot("settings-clash");
  assert.deepEqual(await saved(), [], "nothing changes before the answer");
  await dialog().getByRole("button", { name: "ยกเลิก" }).click();
  await keyIs("ตัดที่ Playhead", "S");
  await press("ตัดที่ Playhead", "KeyF");
  await dialog().getByRole("button", { name: "ย้ายมาใช้ที่นี่" }).click();
  await keyIs("ตัดที่ Playhead", "F");
  await keyIs("เต็มจอ", "ไม่มี");
  // Esc ใช้ไม่ได้ และไม่ปิดหน้าต่าง
  await press("ตัดที่ Playhead", "Escape");
  await dialog().getByText("Esc ใช้เป็นคีย์ลัดไม่ได้").waitFor();
  // คืนค่าทีละคำสั่ง
  await dialog().getByRole("button", { name: "คืนค่าเดิมของ ตัดที่ Playhead" }).click();
  await dialog().getByRole("button", { name: "คืนค่าเดิมของ เต็มจอ" }).click();
  await keyIs("เต็มจอ", "F");
  assert.deepEqual(await saved(), []);
});

test("a new key works at once and the old one stops", async () => {
  await press("ตัดที่ Playhead", "Shift+KeyK");
  await keyIs("ตัดที่ Playhead", "Shift+K");
  await close();
  assert.equal(await button("ตัดที่ Playhead").getAttribute("title"), "ตัดที่ Playhead (Shift+K)");
  await playhead(30);
  await page.keyboard.press("KeyS");
  await page.waitForTimeout(300);
  await waitRanges("ภาพ 1", [[0, 120]]);
  await page.keyboard.press("Shift+KeyK");
  await waitRanges("ภาพ 1", [[0, 30], [30, 120]]);
});

test("changed keys are remembered and can go back to the defaults", async () => {
  await app.crash();
  app = await launch();
  page = app.page;
  await openEditor();
  await keyIs("ตัดที่ Playhead", "Shift+K");
  await dialog().getByRole("button", { name: "คืนค่าเริ่มต้นทั้งหมด" }).click();
  await keyIs("ตัดที่ Playhead", "S");
  await dialog().getByRole("button", { name: "เลิกคืนค่า" }).click();
  await keyIs("ตัดที่ Playhead", "Shift+K");
  await dialog().getByRole("button", { name: "คืนค่าเริ่มต้นทั้งหมด" }).click();
  await keyIs("ตัดที่ Playhead", "S");
  assert.deepEqual(await saved(), []);
});

test("categories are reached by keyboard and the last one is remembered", async () => {
  const selected = () => dialog().getByRole("tab", { selected: true }).innerText();
  await dialog().getByRole("tab", { name: "คีย์ลัด" }).click();
  await page.keyboard.press("ArrowDown");
  assert.equal(await selected(), "พื้นที่และ Proxy");
  await shot("settings-storage");
  await page.keyboard.press("ArrowDown");
  assert.equal(await selected(), "ทั่วไป");
  const quality = dialog().getByRole("radiogroup", { name: "คุณภาพภาพขณะตัดต่อ" });
  await quality.getByText("1/4").click();
  assert.ok(await quality.getByRole("radio", { name: "1/4" }).isChecked());
  await shot("settings-general");
  for (const tab of ["ทั่วไป", "เสียงพากย์", "พื้นที่และ Proxy"]) {
    await dialog().getByRole("tab", { name: tab, exact: true }).click();
    const over = await dialog().getByRole("tabpanel").evaluate((p) => p.lastElementChild.scrollHeight - p.lastElementChild.clientHeight);
    assert.ok(over <= 0, `${tab} needs no scrolling: ${over}`);
  }
  await page.keyboard.press("Escape");
  await dialog().waitFor({ state: "detached" });
  await page.keyboard.press("Control+Comma");
  assert.equal(await selected(), "พื้นที่และ Proxy");
});
