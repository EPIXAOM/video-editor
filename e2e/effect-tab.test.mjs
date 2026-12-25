// แท็บ Effect ในหน้าตัดต่อ ใส่ Effect และ Transition ได้โดยไม่ต้องสลับไปหน้า Effects
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const film = join(work, "คลิป.mp4");
const shots = process.env.VE_SHOTS;
let app;
let page;
const button = (name) => page.getByRole("button", { name, exact: true });
const tab = (name) => page.getByRole("tablist", { name: "รายการทางซ้าย" }).getByRole("tab", { name, exact: true });
const clip = () => page.getByRole("listbox", { name: "ภาพ 1", exact: true }).getByRole("option").first();

before(async () => {
  resetWork();
  execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30:d=2", "-c:v", "libopenh264", "-b:v", "3M", film]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [film]);
  await page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button", { hasText: "คลิป" }).dblclick();
  await clip().waitFor();
});
after(() => app?.crash());

test("effects need a picture clip to be selected", async () => {
  await page.getByRole("listbox", { name: "เสียง 1", exact: true }).click({ position: { x: 200, y: 20 } });
  await page.evaluate(() => document.activeElement?.blur());
  await tab("Effect").click();
  assert.equal(await tab("Effect").getAttribute("aria-selected"), "true");
  await button("ใส่ เบลอ").waitFor();
  assert.ok(await button("ใส่ เบลอ").isDisabled());
  await clip().click({ position: { x: 40, y: 10 } });
  await page.getByText("คลิกเพื่อใส่ให้ 1 คลิปที่เลือก").waitFor();
});

test("an effect and a transition are added from the edit workspace", async () => {
  await button("ใส่ เบลอ").click();
  await page.getByRole("listitem", { name: "Effect เบลอ", exact: true }).waitFor();
  // แท็บเอฟเฟกต์ของแผงขวาเปิดให้เอง ค่าอื่นไม่ปน
  const chosen = page.getByRole("tablist", { name: "ค่าของคลิป" }).getByRole("tab", { selected: true });
  assert.equal(await chosen.textContent(), "เอฟเฟกต์");
  assert.equal(await page.locator("section[aria-label='ค่าภาพ']").count(), 0);
  if (shots) await page.screenshot({ path: join(shots, "effect-tab.png") });
  await page.getByRole("tab", { name: "Transition", exact: true }).click();
  await page.locator("section[aria-label='รายการเอฟเฟกต์'] button[aria-label^='ใส่ ']").first().click();
  await page.waitForFunction(() => document.querySelector("header h1").textContent.includes("ยังไม่บันทึก"));
  await page.evaluate(() => document.activeElement?.blur());
  await page.keyboard.press("Control+KeyZ");
  await page.keyboard.press("Control+KeyZ");
  await page.getByRole("listitem", { name: "Effect เบลอ", exact: true }).waitFor({ state: "detached" });
});

test("files and texts are still one click away", async () => {
  await tab("ข้อความ").click();
  await page.locator("section[aria-label='แบบข้อความ']").waitFor();
  await tab("ไฟล์").click();
  await page.locator("section[aria-label='ไฟล์ในโปรเจกต์']").waitFor();
});
