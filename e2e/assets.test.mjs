// จัดการเสียงที่อัดและภาพนิ่งในหน้าตั้งค่า ใช้ Recycle Bin จริง และเก็บกวาดเฉพาะไฟล์ของ test นี้
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { basename, join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, dropFiles, ffmpeg, launch, openPreferences, resetWork, work } from "./driver.mjs";

const voices = join(work, "data", "voice");
const old = join(voices, "เสียงพากย์ aaaaaaaa.wav");
const held = join(voices, "เสียงพากย์ bbbbbbbb.wav");
const mine = join(voices, "เพลงของฉัน.wav");
const stills = join(work, "งาน.assets", "freeze");
let app;
let page;

const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const manager = () => page.getByRole("region", { name: "เสียงที่อัดและภาพนิ่ง", exact: true });
const row = (path) => manager().getByRole("listitem").filter({ hasText: basename(path) });
const clips = () => page.getByRole("listbox", { name: "ภาพ 1", exact: true }).getByRole("option");
const shot = (name) => process.env.VE_SHOTS && page.screenshot({ path: join(process.env.VE_SHOTS, `${name}.png`) });
async function waitFor(check, what) {
  for (let i = 0; i < 200; i++) {
    if (await check()) return;
    await page.waitForTimeout(50);
  }
  await shot("fail");
  assert.fail(what);
}

/** รายการใน Recycle Bin ของผู้ใช้คนนี้ที่มาจากโฟลเดอร์ทดสอบ ไฟล์ $I เก็บที่อยู่เดิม ไฟล์ $R คือเนื้อหา */
const sid = execFileSync(join(process.env.SystemRoot, "System32", "whoami.exe"), ["/user", "/fo", "csv", "/nh"]).toString().match(/S-1-[\d-]+/)[0];
const bin = join("C:\\$Recycle.Bin", sid);
function recycled() {
  return readdirSync(bin).filter((n) => n.startsWith("$I")).flatMap((name) => {
    const from = readFileSync(join(bin, name)).toString("utf16le");
    return from.includes(work) ? [{ from, info: join(bin, name), content: join(bin, name.replace("$I", "$R")) }] : [];
  });
}
const inBin = (path) => recycled().find((r) => r.from.includes(path));
function sweep() {
  for (const { info, content } of recycled()) {
    rmSync(content, { force: true });
    rmSync(info, { force: true });
  }
}

async function openManager() {
  const dialog = await openPreferences(page, "พื้นที่และ Proxy");
  await button("จัดการไฟล์", dialog).click();
  await manager().waitFor();
}

before(async () => {
  resetWork();
  sweep();
  mkdirSync(voices, { recursive: true });
  for (const path of [old, held, mine]) {
    execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", "sine=300:r=48000:d=2", "-c:a", "pcm_f32le", path]);
  }
  const film = join(work, "ต้นฉบับ.mp4");
  execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=4", "-c:v", "libopenh264", film]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [film]);
  await page.getByText("เพิ่ม 1 ไฟล์").waitFor();
  await page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button").first().dblclick();
  await clips().first().waitFor();
  answerDialog(join(work, "งาน.rvproj"));
  await page.keyboard.press("Control+S");
  await page.getByText("บันทึกแล้ว").waitFor();
  // ภาพนิ่งหนึ่งภาพอยู่บน Timeline
  await page.keyboard.press("Home");
  for (let i = 0; i < 30; i++) await page.keyboard.press("ArrowRight");
  await page.keyboard.press("Shift+F");
  await waitFor(async () => (await clips().count()) === 3, "a freeze frame");
});
after(async () => {
  await app?.crash();
  sweep();
});

test("the list shows what the program made, where it is used, and plays it", async () => {
  const dialog = await openPreferences(page, "พื้นที่และ Proxy");
  await dialog.getByTestId("assets-size").getByText(/3 ไฟล์/).waitFor();
  await shot("settings-assets");
  await button("จัดการไฟล์", dialog).click();
  await row(old).getByText("ไม่ได้ใช้").waitFor();
  assert.equal(await row(mine).count(), 0, "files the user put there are not offered");
  const [still] = readdirSync(stills);
  await row(still).getByText("ใช้บน Timeline ของ งาน").waitFor();
  await button(`ฟัง ${basename(old)}`, manager()).click();
  await waitFor(() => page.locator("audio").evaluate((a) => a.duration > 1.9 && a.currentTime > 0.1), "the recording plays");
  await button(`ดู ${still}`, manager()).click();
  await waitFor(() => page.locator("dialog img").evaluate((i) => i.naturalWidth === 1920), "the still is shown");
  await shot("assets-list");
});

test("unused files go to the Recycle Bin and one that is held open is reported", async () => {
  const script = `$f=[IO.File]::Open('${held}','Open','Read','None'); 'held'; Start-Sleep 60`;
  const holder = spawn("powershell", ["-NoProfile", "-Command", script]);
  try {
    await new Promise((done) => holder.stdout.once("data", done));
    await button("เลือกที่ไม่ได้ใช้ (2)", manager()).click();
    await manager().getByText(/เลือก 2 ไฟล์/).waitFor();
    await button("ย้ายไป Recycle Bin", manager()).click();
    await manager().getByText("ย้าย 1 ไฟล์ไป Recycle Bin แล้ว").waitFor();
    await manager().getByText(/ไฟล์ถูกใช้อยู่/).waitFor();
  } finally {
    holder.kill();
  }
  assert.ok(!existsSync(old) && existsSync(held) && existsSync(mine));
  const moved = inBin(old);
  assert.ok(moved && existsSync(moved.content), "it can be restored from the Recycle Bin");
  assert.equal(await row(old).count(), 0);
  await shot("assets-moved");
});

test("a file in use needs a second yes, and an unplaced one leaves the project too", async () => {
  const still = join(stills, readdirSync(stills)[0]);
  await row(still).getByRole("checkbox").check();
  await button("ย้ายไป Recycle Bin", manager()).click();
  await manager().getByText("ถ้าย้าย โปรเจกต์นั้นจะหาไฟล์ไม่พบ").waitFor();
  await shot("assets-ask");
  await button("ยกเลิก", manager()).click();
  assert.ok(existsSync(still));
  await button("กลับ", manager()).click();
  await page.keyboard.press("Escape");
  // เอาออกจาก Timeline แล้วบันทึก เหลืออยู่แค่ในรายการไฟล์
  await clips().nth(1).click();
  await page.keyboard.press("Delete");
  await waitFor(async () => (await clips().count()) === 2, "clip removed");
  await page.keyboard.press("Control+S");
  await page.getByText("บันทึกแล้ว").waitFor();
  await openManager();
  await row(still).getByText("อยู่ในรายการไฟล์ของ งาน แต่ไม่ได้วาง").waitFor();
  await row(still).getByRole("checkbox").check();
  await button("ย้ายไป Recycle Bin", manager()).click();
  await button("ย้ายอยู่ดี", manager()).click();
  await manager().getByText("ย้าย 1 ไฟล์ไป Recycle Bin แล้ว").waitFor();
  assert.ok(!existsSync(still) && inBin(still));
  await button("กลับ", manager()).click();
  await page.keyboard.press("Escape");
  await waitFor(async () => (await page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button").count()) === 1, "no missing file is left");
  assert.equal(await page.getByText("ที่ตำแหน่งเดิม").count(), 0);
});

test("only files from the list can be removed", async () => {
  const report = await page.evaluate((path) => window.__TAURI_INTERNALS__.invoke("recycle_assets", { paths: [path] }), mine);
  assert.equal(report.moved, 0);
  assert.equal(report.failed.length, 1);
  assert.ok(existsSync(mine));
  await assert.rejects(page.evaluate((path) => window.__TAURI_INTERNALS__.invoke("asset_content", { path }).catch((e) => { throw new Error(e.code); }), mine));
});
