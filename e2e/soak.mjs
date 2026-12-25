// เล่น Timeline วนนาน ๆ แล้วดูว่าหน่วยความจำเพิ่มขึ้นหรือไม่: node e2e/soak.mjs [นาที] [color|audio|text]
// color: ปรับสีทุกคลิปและเปิดแบ่งจอก่อน/หลัง ซึ่งวาดทุกเฟรมสองครั้ง
// text: ข้อความสามชั้นที่เคลื่อนไหวตลอด รวมแบบพิมพ์ทีละตัวซึ่งวาดใหม่แทบทุกเฟรม
// audio: เปิด Filter ครบ 12 ตัวทั้งที่ track และ Master แล้วเล่นในหน้า Audio ที่มาตรวัดขยับตลอด
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { chromium } from "playwright-core";
import { dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const minutes = Number(process.argv[2] ?? 10);
resetWork();
const film = join(work, "4K.mp4");
const hd = join(work, "hd.mp4");
const make = (size, file) =>
  execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", `testsrc2=s=${size}:r=30:d=10`, "-f", "lavfi", "-i",
    "aevalsrc='0.002*sin(880*PI*t)':s=48000:d=10", "-c:v", "libopenh264", "-b:v", "20M", "-c:a", "aac", file]);
make("3840x2160", film);
make("1920x1080", hd);

const app = await launch();
const { page } = app;
await page.getByRole("button", { name: "สร้างโปรเจกต์", exact: true }).click();
await dropFiles(page, [film, hd]);
await page.getByTitle("มี Proxy แล้ว").waitFor({ timeout: 60_000 });
for (const name of ["4K", "hd"]) await page.locator("li button", { hasText: name }).dblclick();
await page.waitForFunction(() => document.querySelectorAll("[role=option][data-start]").length === 4);
// ภาพใหญ่สุดใช้ข้อมูลมากสุด จึงเห็นปัญหาได้เร็วกว่า
await page.locator("section[aria-label='จอภาพ']").getByLabel("คุณภาพ Preview").selectOption("full");

if (process.argv[3] === "color") {
  await page.evaluate(() => document.activeElement?.blur());
  await page.keyboard.press("Shift+KeyZ");
  await page.keyboard.press("Home");
  await page.keyboard.press("Control+Digit4");
  await page.getByLabel("อุณหภูมิสี", { exact: true }).fill("40");
  await page.getByLabel("อุณหภูมิสี", { exact: true }).press("Enter");
  const clips = page.getByRole("listbox", { name: "ภาพ 1", exact: true }).getByRole("option");
  await clips.nth(0).click({ position: { x: 60, y: 40 } });
  await clips.nth(1).click({ position: { x: 60, y: 40 }, modifiers: ["Control"] });
  await page.getByRole("button", { name: "ใช้สีนี้กับอีก 1 คลิป", exact: true }).click();
  await page.getByRole("radio", { name: "แบ่งจอ", exact: true }).click();
  await page.evaluate(() => document.activeElement?.blur());
}

if (process.argv[3] === "text") {
  await page.getByRole("tab", { name: "ข้อความ", exact: true }).click();
  for (const name of ["พิมพ์ดีด", "ตัวเส้นขอบ", "ชื่อผู้พูด"]) {
    await page.evaluate(() => document.activeElement?.blur());
    await page.keyboard.press("Home");
    const before = await page.locator("[role=option][data-start]").count();
    await page.getByRole("button", { name: `วางข้อความแบบ ${name}`, exact: true }).click();
    await page.waitForFunction((n) => document.querySelectorAll("[role=option][data-start]").length === n + 1, before);
    await page.getByLabel("ความยาว Animation ตอนเข้า (s)", { exact: true }).fill("4");
    await page.getByLabel("ความยาว Animation ตอนเข้า (s)", { exact: true }).press("Enter");
  }
  await page.evaluate(() => document.activeElement?.blur());
}

if (process.argv[3] === "audio") {
  await page.keyboard.press("Control+Digit5");
  const add = page.getByLabel("เพิ่ม Filter", { exact: true });
  const cards = page.locator("aside[aria-label='Filter เสียง'] li[aria-label^='Filter ']");
  const kinds = await add.locator("option").evaluateAll((all) => all.map((o) => o.value).filter(Boolean));
  for (const strip of ["เสียง 1", "Master"]) {
    await page.getByRole("group", { name: `ช่อง ${strip}`, exact: true }).getByRole("button", { name: strip, exact: true }).click();
    for (const [i, kind] of kinds.entries()) {
      await add.selectOption(kind);
      await cards.nth(i).waitFor();
    }
  }
  await page.evaluate(() => document.activeElement?.blur());
}

const memory = () => {
  const script = `$all = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,Name,PrivatePageCount
    $ids = @(${app.pid}); do { $n = $ids.Count; $ids += @($all | ? { $ids -contains $_.ParentProcessId -and $ids -notcontains $_.ProcessId } | % ProcessId) } while ($ids.Count -gt $n)
    $mine = $all | ? { $ids -contains $_.ProcessId }
    'video-editor.exe','msedgewebview2.exe','ffmpeg.exe' | % { $name = $_; $g = @($mine | ? Name -eq $name); '{0} {1}' -f $g.Count, [math]::Round(($g | Measure-Object PrivatePageCount -Sum).Sum / 1MB) }`;
  return execFileSync("powershell", ["-NoProfile", "-Command", script]).toString().trim().split(/\r?\n/).map((l) => Number(l.split(" ")[1]));
};

// DevTools ที่ต่ออยู่จะเก็บสคริปต์ทุกข้อความที่ Rust ส่งมา หน่วยความจำจึงโตโดยที่โปรแกรมไม่ได้รั่ว
// จึงให้หน้าจอเล่นวนเอง แล้วตัดการเชื่อมต่อระหว่างวัด
await page.evaluate(() => {
  window.soakLoops = 0;
  setInterval(() => {
    if (!document.querySelector("button[aria-label='เล่น']")) return;
    for (const [code, key] of [["Home", "Home"], ["Space", " "]]) {
      window.dispatchEvent(new KeyboardEvent("keydown", { code, key, bubbles: true, cancelable: true }));
    }
    window.soakLoops++;
  }, 500);
});
await page.context().browser().close();

const started = performance.now();
const elapsed = () => (performance.now() - started) / 60_000;
console.log("นาที\tโปรแกรม MB\tWebView MB\tFFmpeg MB");
for (let next = 0; next <= minutes; next++) {
  await sleep(Math.max(0, next * 60_000 - (performance.now() - started)));
  console.log([elapsed().toFixed(1), ...memory()].join("\t"));
}
const browser = await chromium.connectOverCDP("http://127.0.0.1:9333");
const again = browser.contexts()[0].pages()[0];
console.log("เล่นไป", await again.evaluate(() => window.soakLoops), "รอบ ข้อผิดพลาดบนจอ:", await again.getByRole("alert").count());
await app.crash();
process.exit(0);
