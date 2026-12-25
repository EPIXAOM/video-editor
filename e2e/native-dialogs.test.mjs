// หน้าต่างเลือกไฟล์ของ Windows ตัวจริง ซึ่ง test อื่นข้ามไป
import assert from "node:assert/strict";
import { execFile, execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { promisify } from "node:util";
import { ffmpeg, launch, resetWork, work } from "./driver.mjs";

const run = promisify(execFile);

test("import, save, open and export through the real Windows dialogs", async () => {
  resetWork();
  const clip = join(work, "คลิป จริง.mp4");
  const project = join(work, "โปรเจกต์ จริง.rvproj");
  execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", "testsrc2=d=1", "-c:v", "libopenh264", clip]);
  const app = await launch({ realDialogs: true });
  const { page } = app;
  const answer = (path) =>
    run("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", join(import.meta.dirname, "answer-dialog.ps1"), "-AppId", String(app.pid)], {
      env: { ...process.env, VE_ANSWER: path }, timeout: 40_000,
    }).then((r) => console.log(r.stdout.trim()));
  try {
    await page.getByRole("button", { name: "สร้างโปรเจกต์" }).click();
    await page.keyboard.press("Control+I");
    await answer(clip);
    await page.getByText("เพิ่ม 1 ไฟล์").waitFor();
    await page.keyboard.press("Control+S");
    await answer(project);
    await page.getByText("บันทึกแล้ว").waitFor();
    assert.ok(existsSync(project));
    await page.keyboard.press("Control+O");
    await answer(project);
    await page.getByRole("heading", { name: "โปรเจกต์ จริง", exact: true }).waitFor();
    // ประวัติการแก้ไขว่างแปลว่าเปิดจากไฟล์ใหม่แล้วจริง
    await page.locator("button[aria-label='เลิกทำ']:disabled").waitFor();
    assert.equal(await page.locator("section li").count(), 1);

    await page.locator("section li button").first().dblclick();
    await page.locator("[role=option]").first().waitFor();
    await page.keyboard.press("Control+E");
    await page.waitForFunction(() => document.querySelector("dialog button[type=submit]")?.disabled === false, null, { timeout: 30_000 });
    await page.getByRole("button", { name: "เลือกที่บันทึกแล้วส่งออก" }).click();
    // ไม่พิมพ์นามสกุล Windows ต้องเติม .mp4 ให้
    await answer(join(work, "วิดีโอ จริง"));
    await page.getByRole("heading", { name: "ส่งออกเสร็จแล้ว" }).waitFor({ timeout: 60_000 });
    assert.ok(existsSync(join(work, "วิดีโอ จริง.mp4")));
  } finally {
    await app.crash();
  }
});
