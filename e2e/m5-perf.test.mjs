// 512 คลิปที่มีทั้งภาพและเสียง (1,024 กล่องบน Timeline) เลื่อนและ zoom แล้ววัดเวลาของทุกเฟรมที่วาด
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const clipFile = join(work, "สั้น.mp4");
let app;
let page;

const button = (name) => page.getByRole("button", { name, exact: true });

before(async () => {
  resetWork();
  execFileSync(ffmpeg, [
    "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=1", "-f", "lavfi", "-i", "sine=f=440:d=1",
    "-c:v", "libopenh264", "-shortest", clipFile,
  ]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [clipFile]);
  await page.getByText("เพิ่ม 1 ไฟล์").waitFor();
  await page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button").first().dblclick();
  // คัดลอกทั้งหมดแล้ววางต่อท้าย จำนวนคลิปเพิ่มเป็นสองเท่าทุกรอบ
  for (let n = 2; n <= 512; n *= 2) {
    await page.keyboard.press("Control+A");
    await page.keyboard.press("Control+C");
    await page.keyboard.press("End");
    await page.keyboard.press("Control+V");
    await page.waitForFunction(async (n) => {
      const view = await window.__TAURI_INTERNALS__.invoke("session_view");
      return view.project.tracks.flatMap((t) => t.clips).length === n * 2;
    }, n, { timeout: 30_000, polling: 200 });
  }
  await page.keyboard.press("Escape");
  await page.locator("[data-testid=timeline]").click({ position: { x: 5, y: 5 } });
});
after(() => app?.crash());

/** เรียก `step` ทุกเฟรมเป็นเวลา `ms` แล้วคืนระยะห่างระหว่างเฟรม */
const measure = (kind, ms) =>
  page.evaluate(async ({ kind, ms }) => {
    const scroller = document.querySelector("[data-testid=timeline]");
    const box = scroller.getBoundingClientRect();
    const wheel = (deltaY, ctrlKey) =>
      scroller.dispatchEvent(new WheelEvent("wheel", {
        deltaY, ctrlKey, clientX: box.left + box.width / 2, clientY: box.top + 40, bubbles: true, cancelable: true,
      }));
    const gaps = [];
    let last = performance.now();
    const start = last;
    let i = 0;
    await new Promise((done) => {
      const tick = (now) => {
        gaps.push(now - last);
        last = now;
        i++;
        if (kind === "scroll") wheel(120, false);
        // zoom ออกจนเห็นทุกคลิป แล้ว zoom เข้า สลับไปมา
        else wheel(Math.floor(i / 60) % 2 === 0 ? 60 : -60, true);
        if (now - start < ms) requestAnimationFrame(tick);
        else done();
      };
      requestAnimationFrame(tick);
    });
    gaps.shift();
    const shown = document.querySelectorAll("[data-testid=timeline] [role=option]").length;
    return { gaps, shown };
  }, { kind, ms });

function report(name, { gaps, shown }) {
  const sorted = [...gaps].sort((a, b) => a - b);
  const sum = gaps.reduce((a, b) => a + b, 0);
  const fps = (gaps.length * 1000) / sum;
  const p95 = sorted[Math.floor(sorted.length * 0.95)];
  const worst = sorted.at(-1);
  console.log(`${name}: ${fps.toFixed(1)} fps, 95% of frames ≤ ${p95.toFixed(1)} ms, worst ${worst.toFixed(1)} ms, ${shown} boxes drawn at the end`);
  return fps;
}

test("512 clips with sound reach the timeline", async () => {
  const view = await page.evaluate(() => window.__TAURI_INTERNALS__.invoke("session_view"));
  assert.equal(view.project.tracks.flatMap((t) => t.clips).length, 1024);
});

test("scrolling stays at 50 fps or more", async () => {
  await button("ให้เห็นทั้ง Timeline").click();
  // ขยายจนเหลือคลิปบนจอไม่เกิน 120 กล่อง แต่ละคลิปจึงกว้างพอจะมีชื่อและ Waveform
  const drawn = () => page.locator("[data-testid=timeline] [role=option]").count();
  for (let i = 0; i < 60 && (await drawn()) > 120; i++) await page.keyboard.press("Equal");
  const wave = await page.locator("[data-testid=timeline] [data-testid=waveform]").count();
  console.log(`${await drawn()} boxes and ${wave} waveforms on screen before scrolling`);
  assert.ok(wave >= 20, `${wave}`);
  const fps = report("scroll", await measure("scroll", 4000));
  assert.ok(fps >= 50, `${fps}`);
});

test("zooming in and out stays at 50 fps or more", async () => {
  const fps = report("zoom", await measure("zoom", 4000));
  assert.ok(fps >= 50, `${fps}`);
});
