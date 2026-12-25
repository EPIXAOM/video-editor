// โฟลเดอร์ในแถบไฟล์: สร้าง ตั้งชื่อ ซ้อนกัน ย้าย ลบ และนำเข้าโฟลเดอร์ตามโครงสร้างบนดิสก์
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, dropFiles, ffmpeg, fromMenu, launch, resetWork, searchBox, work } from "./driver.mjs";

const trip = join(work, "ทริป 🌊");
const files = [["คลิปรวม.png"], ["วันที่ 1", "ทะเล.png"], ["วันที่ 1", "เช้า", "หาด.png"], ["วันที่ 2", "เขา.png"]].map((p) => join(trip, ...p));
let app;
let page;
const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const panel = () => page.locator("section[aria-label='ไฟล์ในโปรเจกต์']");
const folder = (name) => panel().getByRole("button", { name: `โฟลเดอร์ ${name}`, exact: true });
const tile = (name) => panel().locator("li button", { hasText: name });
const crumbs = () => page.getByRole("navigation", { name: "ตำแหน่งโฟลเดอร์" });
const input = () => page.getByLabel("ชื่อโฟลเดอร์", { exact: true });
const menu = (name) => page.getByRole("menuitem", { name, exact: false });
const shot = (name) => process.env.VE_SHOTS && page.screenshot({ path: join(process.env.VE_SHOTS, `${name}.png`) });
const project = async () => (await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("session_view"))).project;
/** ["ทริป", "ทริป/วันที่ 1: ทะเล.png", …] */
async function tree() {
  const { folders = [], media } = await project();
  const path = (f) => (f.parent ? `${path(folders.find((p) => p.id === f.parent))}/` : "") + f.name;
  const name = (id) => media.find((m) => m.id === id).path.split("\\").at(-1);
  return folders.map((f) => [path(f), ...f.media.map(name)].join(": ")).sort();
}
const shown = () => panel().locator("li button").evaluateAll((all) => all.map((b) => b.querySelector(".truncate").textContent));

async function waitFor(check, what) {
  for (let i = 0; i < 100; i++) {
    if (await check()) return;
    await page.waitForTimeout(50);
  }
  await shot("fail");
  assert.fail(`${what}: ${JSON.stringify([await tree(), await shown()])}`);
}
const lists = (...wanted) => waitFor(async () => JSON.stringify(await shown()) === JSON.stringify(wanted), `shows ${wanted}`);
const is = (...wanted) => waitFor(async () => JSON.stringify(await tree()) === JSON.stringify([...wanted].sort()), `tree ${wanted}`);
async function drag(from, to, drop = true) {
  await from.scrollIntoViewIfNeeded();
  const [a, b] = [await from.boundingBox(), await to.boundingBox()];
  await page.mouse.move(a.x + a.width / 2, a.y + a.height / 2);
  await page.mouse.down();
  await page.mouse.move(b.x + b.width / 2, b.y + b.height / 2, { steps: 6 });
  if (drop) await page.mouse.up();
}
const blur = () => page.evaluate(() => document.activeElement?.blur());

before(async () => {
  resetWork();
  for (const dir of [join(trip, "วันที่ 1", "เช้า"), join(trip, "วันที่ 2"), join(trip, "ว่าง")]) mkdirSync(dir, { recursive: true });
  files.forEach((path, i) =>
    execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", `color=${["red", "green", "blue", "orange"][i]}:s=320x180`, "-frames:v", "1", path]));
  app = await launch();
  page = app.page;
  page.on("pageerror", (e) => console.log("หน้าจอผิดพลาด:", e.message));
  await button("สร้างโปรเจกต์").click();
});
after(() => app?.crash());

test("a folder from disk keeps its subfolders", async () => {
  answerDialog(trip);
  await page.keyboard.press("Control+Shift+I");
  await page.getByText("เพิ่ม 4 ไฟล์").waitFor();
  const whole = ["ทริป 🌊: คลิปรวม.png", "ทริป 🌊/วันที่ 1: ทะเล.png", "ทริป 🌊/วันที่ 1/เช้า: หาด.png", "ทริป 🌊/วันที่ 2: เขา.png"];
  await is(...whole);
  await lists("ทริป 🌊");
  await folder("ทริป 🌊").getByText("4 ไฟล์ · 2 โฟลเดอร์").waitFor();
  await folder("ทริป 🌊").dblclick();
  await lists("วันที่ 1", "วันที่ 2", "คลิปรวม.png");
  await page.waitForTimeout(400);
  await shot("folders-grid");
  await folder("วันที่ 1").focus();
  await page.keyboard.press("Enter");
  await lists("เช้า", "ทะเล.png");
  assert.deepEqual(await crumbs().getByRole("button").allTextContents(), ["ไฟล์ทั้งหมด", "ทริป 🌊", "วันที่ 1"]);
  await fromMenu(page, "มุมมอง", "แบบรายการ");
  await shot("folders-list");
  // แผงแคบต้องยังอ่านชื่อได้
  const widths = await panel().locator("li button .flex-1").evaluateAll((all) => all.map((s) => s.clientWidth));
  assert.ok(widths.length === 2 && widths.every((w) => w > 60), widths.join());
  await fromMenu(page, "มุมมอง", "แบบภาพ");

  // เลิกทำทั้งชุดในขั้นเดียว และหน้าจอไม่ค้างอยู่ในโฟลเดอร์ที่ไม่มีแล้ว
  await blur();
  await page.keyboard.press("Control+Z");
  await page.getByText("ลากไฟล์มาวางที่นี่เพื่อเริ่ม").waitFor();
  assert.equal(await crumbs().count(), 0);
  await page.keyboard.press("Control+Y");
  await is(...whole);
  // ลากโฟลเดอร์เดิมมาวางซ้ำไม่ได้โฟลเดอร์ซ้ำ
  await dropFiles(page, [trip]);
  await page.getByText("ข้าม 4 ไฟล์ที่มีอยู่แล้ว").waitFor();
  await is(...whole);
});

test("the add button opens a menu that closes again, by mouse and by keyboard", async () => {
  const add = button("เพิ่มไฟล์หรือโฟลเดอร์");
  const items = page.locator("[role=menu]");
  await add.click();
  assert.deepEqual(await items.locator("[role=menuitem] span:first-of-type").allTextContents(), ["นำเข้าไฟล์", "นำเข้าทั้งโฟลเดอร์", "สร้างโฟลเดอร์ใหม่", "เพิ่ม Smart Bin (โฟลเดอร์ที่ให้โปรแกรมเฝ้าดู)"]);
  await shot("add-menu");
  await add.click();
  await items.waitFor({ state: "detached" });
  await page.keyboard.press("Enter");
  await items.waitFor();
  await page.keyboard.press("Escape");
  await items.waitFor({ state: "detached" });
  assert.ok(await add.evaluate((e) => e === document.activeElement), "focus returns to the button");
  await button("มุมมอง").click();
  await shot("view-menu");
  await page.keyboard.press("Escape");
  // ปิดช่องค้นหาแล้วคำค้นหายไปด้วย
  await (await searchBox(page)).fill("ไม่มีแน่");
  await panel().getByText("ไม่พบไฟล์หรือโฟลเดอร์ที่ชื่อมี").waitFor();
  await button("ค้นหา").click();
  await lists("ทริป 🌊");
  assert.equal(await page.getByLabel("ค้นหาชื่อไฟล์").count(), 0);
});

test("search finds files in subfolders of the open folder", async () => {
  const search = await searchBox(page);
  await search.fill("หาด");
  await lists("หาด.png");
  await search.fill("วันที่");
  await lists("วันที่ 1", "วันที่ 2");
  await folder("วันที่ 2").dblclick();
  await lists("เขา.png");
  assert.equal(await search.inputValue(), "");
  await search.fill("หาด");
  await panel().getByText("ไม่พบไฟล์หรือโฟลเดอร์ที่ชื่อมี").waitFor();
  await button("ล้างคำค้นหา").click();
  await button("ไฟล์ทั้งหมด", crumbs()).click();
  await lists("ทริป 🌊");
});

test("a new folder is named at once, holds imports, and takes dragged items", async () => {
  await fromMenu(page, "เพิ่ม", "สร้างโฟลเดอร์ใหม่");
  await input().waitFor();
  await page.keyboard.type("ใช้จริง");
  await page.keyboard.press("Enter");
  await folder("ใช้จริง").dblclick();
  await panel().getByText("โฟลเดอร์นี้ยังว่าง").waitFor();
  await fromMenu(page, "เพิ่ม", "สร้างโฟลเดอร์ใหม่");
  await input().fill("ข้างใน");
  await input().press("Enter");
  await folder("ข้างใน").waitFor();
  const own = join(work, "เดี่ยว.png");
  execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", "color=white:s=64x64", "-frames:v", "1", own]);
  await dropFiles(page, [own]);
  await lists("ข้างใน", "เดี่ยว.png");
  // ลากไฟล์ลงโฟลเดอร์ แล้วลากโฟลเดอร์ออกไปชั้นนอกสุดด้วยชื่อด้านบน
  await drag(tile("เดี่ยว.png"), folder("ข้างใน"), false);
  await shot("folders-drag");
  await page.mouse.up();
  await lists("ข้างใน");
  await folder("ข้างใน").getByText("1 ไฟล์").waitFor();
  await drag(folder("ข้างใน"), button("ไฟล์ทั้งหมด", crumbs()));
  await panel().getByText("โฟลเดอร์นี้ยังว่าง").waitFor();
  await button("ไฟล์ทั้งหมด", crumbs()).click();
  await waitFor(async () => (await shown()).length === 3, "three folders outside");
  // เมนูย้ายได้เหมือนลาก และไม่เสนอตัวเอง
  await folder("ข้างใน").click({ button: "right" });
  assert.equal(await menu("ข้างใน").count(), 1, "only the dissolve entry mentions it");
  await shot("folders-menu");
  await menu("ทริป 🌊 › วันที่ 2").click();
  await waitFor(async () => (await tree()).includes("ทริป 🌊/วันที่ 2/ข้างใน: เดี่ยว.png"), "moved by menu");
});

test("rename, dissolve and delete, all undoable, and files on disk stay", async () => {
  await folder("ใช้จริง").click();
  await page.keyboard.press("F2");
  await input().fill("ชื่อใหม่");
  await input().press("Escape");
  await folder("ใช้จริง").click();
  await page.keyboard.press("F2");
  await input().fill("คลังภาพ");
  await panel().click({ position: { x: 20, y: 400 } });
  await folder("คลังภาพ").waitFor();

  await folder("ทริป 🌊").dblclick();
  await folder("วันที่ 1").click({ button: "right" });
  await menu("ยุบโฟลเดอร์").click();
  await lists("เช้า", "วันที่ 2", "คลิปรวม.png", "ทะเล.png");
  await button("ไฟล์ทั้งหมด", crumbs()).click();

  // ไฟล์ข้างในถูกใช้อยู่จึงลบไม่ได้ และบอกเหตุผล
  await folder("ทริป 🌊").dblclick();
  await tile("ทะเล.png").dblclick();
  await page.locator("[role=option][data-start]").first().waitFor();
  await button("ไฟล์ทั้งหมด", crumbs()).click();
  const count = (await project()).media.length;
  await folder("ทริป 🌊").click();
  await page.keyboard.press("Delete");
  await page.getByRole("alert").getByText("ถูกใช้อยู่บน Timeline").waitFor();
  assert.equal((await project()).media.length, count);
  await page.keyboard.press("Control+Z");
  await waitFor(async () => (await page.locator("[role=option][data-start]").count()) === 0, "clip is gone");
  await folder("ทริป 🌊").click();
  await page.keyboard.press("Delete");
  await is("คลังภาพ");
  assert.equal((await project()).media.length, 0);
  assert.ok(files.every((f) => existsSync(f)));
  await page.keyboard.press("Control+Z");
  await waitFor(async () => (await project()).media.length === count, "undone");

  // เลือกคลิปหรือไฟล์แล้ว Delete ต้องไม่ลบโฟลเดอร์ที่เคยเลือก
  await folder("คลังภาพ").click();
  await folder("ทริป 🌊").click({ modifiers: ["Control"] });
  await page.getByText("เลือก 2 โฟลเดอร์").waitFor();
  await panel().click({ position: { x: 20, y: 400 } });
  await page.keyboard.press("Delete");
  assert.equal((await tree()).length, 5);
});

test("pinned folders open from a bar that scrolls sideways", async () => {
  const bar = page.getByRole("group", { name: "โฟลเดอร์ที่ปักไว้" });
  const pin = (name) => bar.getByRole("button", { name: `เปิด ${name} ที่ปักไว้`, exact: true });
  assert.equal(await bar.count(), 0, "no empty bar before the first pin");
  await folder("ทริป 🌊").click({ button: "right" });
  await menu("ปักโฟลเดอร์ไว้บนแถบ").click();
  await pin("ทริป 🌊").waitFor();
  await folder("ทริป 🌊").dblclick();
  await folder("วันที่ 2").dblclick();
  await button("ปักโฟลเดอร์นี้ไว้บนแถบ").click();
  await pin("ทริป 🌊").click();
  await lists("เช้า", "วันที่ 2", "คลิปรวม.png", "ทะเล.png");
  assert.equal(await pin("ทริป 🌊").getAttribute("aria-current"), "location");
  // วางไฟล์บนปุ่มเพื่อย้ายเข้าโฟลเดอร์นั้น
  await drag(tile("คลิปรวม.png"), pin("วันที่ 2"));
  await waitFor(async () => (await tree()).some((f) => f.startsWith("ทริป 🌊/วันที่ 2: ") && f.includes("คลิปรวม.png")), "moved onto the pin");
  await page.keyboard.press("Control+Z");
  await lists("เช้า", "วันที่ 2", "คลิปรวม.png", "ทะเล.png");

  // ปุ่มเกินความกว้าง เลื่อนได้ทั้งล้อเมาส์และปุ่มลูกศร
  await button("ไฟล์ทั้งหมด", crumbs()).click();
  for (const name of ["เพลงประกอบ", "ภาพนิ่งทั้งหมด", "สัมภาษณ์"]) {
    await fromMenu(page, "เพิ่ม", "สร้างโฟลเดอร์ใหม่");
    await input().fill(name);
    await input().press("Enter");
    await folder(name).click({ button: "right" });
    await menu("ปักโฟลเดอร์ไว้บนแถบ").click();
    await pin(name).waitFor();
  }
  const [left, right] = [button("เลื่อนแถบไปทางซ้าย"), button("เลื่อนแถบไปทางขวา")];
  await waitFor(async () => (await left.isEnabled()) && !(await right.isEnabled()), "the new pin is in view");
  await shot("pins");
  await left.click();
  await waitFor(async () => (await right.isEnabled()) && !(await left.isEnabled()), "scrolled left");
  const at = await pin("ทริป 🌊").boundingBox();
  await page.mouse.move(at.x + 20, at.y + 10);
  await page.mouse.wheel(0, 2000);
  await waitFor(async () => (await left.isEnabled()) && !(await right.isEnabled()), "the wheel scrolls it");

  await pin("สัมภาษณ์").click({ button: "right" });
  await menu("เลิกปักโฟลเดอร์").click();
  await pin("สัมภาษณ์").waitFor({ state: "detached" });
  await page.keyboard.press("Control+Z");
  await pin("สัมภาษณ์").waitFor();
});

test("folders survive save and reopen", async () => {
  const before = await tree();
  const path = join(work, "งาน.rvproj");
  answerDialog(path);
  await page.keyboard.press("Control+S");
  await page.getByText("บันทึกแล้ว").waitFor();
  answerDialog(path);
  await page.keyboard.press("Control+O");
  await waitFor(async () => (await page.getByText("บันทึกแล้ว").count()) === 0, "reopened");
  assert.deepEqual(await tree(), before);
  await folder("ทริป 🌊").waitFor();
  assert.equal((await project()).folders.filter((f) => f.pinned).length, 5);
  await button("เปิด วันที่ 2 ที่ปักไว้").click();
  assert.deepEqual(await crumbs().getByRole("button").allTextContents(), ["ไฟล์ทั้งหมด", "ทริป 🌊", "วันที่ 2"]);
});
