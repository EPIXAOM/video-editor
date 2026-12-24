// ปรับคีย์ลัด: แจ้งเมื่อชนก่อนบันทึก ใช้ได้ทันที และจำไว้หลังเปิดโปรแกรมใหม่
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
  await files().first().dblclick();
  await waitRanges("ภาพ 1", [[0, 120]]);
});
after(() => app?.crash());

const dialog = () => page.getByRole("dialog");
const keyButton = (label) => dialog().getByRole("button", { name: `คีย์ของ ${label}`, exact: true });
async function openEditor() {
  await button("ตั้งค่าโปรแกรม").click();
  await dialog().getByRole("button", { name: "ปรับคีย์ลัด" }).click();
  await dialog().getByRole("list", { name: "รายการคีย์ลัด" }).waitFor();
}

test("a clashing key is reported and cannot be saved", async () => {
  await openEditor();
  await keyButton("ตัดที่ Playhead").click();
  await page.keyboard.press("KeyF");
  await dialog().getByText("ชนกับ เต็มจอ").waitFor();
  await dialog().getByText("ชนกับ ตัดที่ Playhead").waitFor();
  await dialog().getByText("มีคีย์ชนกัน 2 คำสั่ง แก้ก่อนบันทึก").waitFor();
  assert.equal(await dialog().getByRole("button", { name: "บันทึก", exact: true }).isDisabled(), true);
  await page.screenshot({ path: join(work, "shortcuts.png") });
  // Esc ใช้ไม่ได้ และไม่ปิดหน้าต่าง
  await keyButton("ตัดที่ Playhead").click();
  await page.keyboard.press("Escape");
  await dialog().getByText("Esc ใช้เป็นคีย์ลัดไม่ได้").waitFor();
});

test("a new key works at once and the old one stops", async () => {
  await keyButton("ตัดที่ Playhead").click();
  await page.keyboard.press("Shift+KeyK");
  await dialog().getByText("มีคีย์ชนกัน").waitFor({ state: "detached" });
  assert.equal(await keyButton("ตัดที่ Playhead").innerText(), "Shift+K");
  await dialog().getByRole("button", { name: "บันทึก", exact: true }).click();
  await dialog().getByText("เปลี่ยนไว้ 1 คำสั่ง").waitFor();
  await dialog().getByRole("button", { name: "เสร็จ" }).click();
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
  assert.equal(await keyButton("ตัดที่ Playhead").innerText(), "Shift+K");
  await dialog().getByRole("button", { name: "คืนค่าเริ่มต้นทั้งหมด" }).click();
  assert.equal(await keyButton("ตัดที่ Playhead").innerText(), "S");
  await dialog().getByRole("button", { name: "บันทึก", exact: true }).click();
  await dialog().getByText("ใช้ค่าเริ่มต้นทั้งหมด").waitFor();
});
