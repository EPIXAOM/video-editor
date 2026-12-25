// ไฟล์ที่มีเสียงหลายแทร็ก: วางตาม track ที่รออยู่ เลือกแทร็กจากเมนูคลิกขวา แยก และรวมคืน
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const film = join(work, "อัดจอ.mkv");
const project = join(work, "เสียงหลายแทร็ก.rvproj");
const output = join(work, "ผล.mp4");
const shots = process.env.VE_SHOTS;
let app;
let page;

const button = (name) => page.getByRole("button", { name, exact: true });
const lane = (name) => page.getByRole("listbox", { name, exact: true });
const clip = (name, nth = 0) => lane(name).getByRole("option").nth(nth);
const clips = () =>
  page.evaluate(() =>
    Object.fromEntries([...document.querySelectorAll("[data-testid=timeline] [data-track]")].map((row) => [
      row.getAttribute("aria-label"),
      [...row.querySelectorAll("[role=option]")].map((c) => [+c.dataset.start, +c.dataset.end, c.title.split(" – ")[0]]),
    ])));
async function waitClips(expected) {
  for (let i = 0; i < 100; i++) {
    if (JSON.stringify(await clips()) === JSON.stringify(expected)) return;
    await page.waitForTimeout(50);
  }
  assert.deepEqual(await clips(), expected);
}
const ONE = "เสียง 1 · Game", TWO = "เสียง 2 · ไมค์", THREE = "เสียง 3";
const PICTURE = [0, 60, "อัดจอ.mkv"];
const all = { "ภาพ 1": [PICTURE], "เสียง 1": [[0, 60, ONE]], "เสียง 2": [[0, 60, TWO]], "เสียง 3": [[0, 60, THREE]] };

async function menu(target, name, shot) {
  await target.click({ button: "right", position: { x: 40, y: 20 } });
  const item = page.getByRole("menu").locator("button", { hasText: name });
  await item.waitFor();
  if (shot && shots) await page.screenshot({ path: join(shots, `${shot}.png`) });
  await item.click();
}
const blur = () => page.evaluate(() => document.activeElement?.blur());

before(async () => {
  resetWork();
  const tone = (hz) => ["-f", "lavfi", "-i", `sine=frequency=${hz}:sample_rate=48000:duration=2`];
  execFileSync(ffmpeg, [
    "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=30:d=2", ...tone(400), ...tone(1000), ...tone(2500),
    "-map", "0", "-map", "1", "-map", "2", "-map", "3", "-c:v", "libopenh264", "-b:v", "3M", "-c:a", "aac",
    "-metadata:s:a:0", "title=Game", "-metadata:s:a:1", "title=ไมค์", film,
  ]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [film]);
  await page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button", { hasText: "อัดจอ" }).waitFor();
});
after(() => app?.crash());

const add = () => page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button", { hasText: "อัดจอ" }).dblclick();
const undo = async () => {
  await blur();
  await page.keyboard.press("Control+KeyZ");
};

test("one audio track gets one sound, and the program says there are more", async () => {
  await add();
  await waitClips({ "ภาพ 1": [PICTURE], "เสียง 1": [[0, 60, ONE]] });
  await page.getByText("มีเสียง 3 แทร็ก วางไป 1 แทร็ก").waitFor();
});

test("the right-click menu adds and removes sounds", async () => {
  await blur();
  await page.keyboard.press("Shift+KeyZ");
  await menu(clip("ภาพ 1"), "ไมค์", "sounds-menu");
  await waitClips({ "ภาพ 1": [PICTURE], "เสียง 1": [[0, 60, ONE]], "เสียง 2": [[0, 60, TWO]] });
  await menu(clip("เสียง 1"), "ใช้เสียงทุกแทร็ก");
  await waitClips(all);
  await page.waitForFunction(() => document.querySelectorAll("canvas[data-ready=true]").length === 3);
  await page.waitForTimeout(300);
  if (shots) await page.screenshot({ path: join(shots, "sounds-all.png") });
  await menu(clip("ภาพ 1"), "Game");
  await waitClips({ ...all, "เสียง 1": [] });
  await undo();
  await waitClips(all);
});

test("a file placed while audio tracks are waiting fills them", async () => {
  await clip("ภาพ 1").click();
  await page.keyboard.press("Delete");
  await waitClips({ "ภาพ 1": [], "เสียง 1": [], "เสียง 2": [], "เสียง 3": [] });
  await add();
  await waitClips(all);
});

test("sound is detached, moved alone and joined again", async () => {
  await menu(clip("เสียง 2"), "แยกเฉพาะเสียงนี้");
  await page.waitForFunction(() => document.querySelectorAll("[role=option][aria-selected=true][data-start]").length === 1);
  const box = await clip("เสียง 2").boundingBox();
  await page.mouse.move(box.x + 60, box.y + 20);
  await page.mouse.down();
  for (let i = 1; i <= 8; i++) await page.mouse.move(box.x + 60 + i * 20, box.y + 20);
  await page.mouse.up();
  await page.waitForFunction(() => +document.querySelector("[aria-label='เสียง 2'] [role=option]").dataset.start > 0);
  const moved = await clips();
  assert.deepEqual({ ...moved, "เสียง 2": [] }, { ...all, "เสียง 2": [] }, "the others stay");
  await menu(clip("ภาพ 1"), "รวมเสียงกลับเข้าคลิป", "sounds-detached");
  await waitClips(all);

  await menu(clip("ภาพ 1"), "แยกเสียงออกจากคลิป");
  await page.waitForFunction(() => document.querySelectorAll("[role=option][aria-selected=true][data-start]").length === 1);
  await blur();
  await page.keyboard.press("Delete");
  await waitClips({ ...all, "ภาพ 1": [] });
  await undo();
  await waitClips(all);
  await clip("ภาพ 1").click();
  await page.keyboard.press("Control+KeyL");
  await waitClips(all);
  await page.waitForFunction(() => document.querySelectorAll("[role=option][aria-selected=true][data-start]").length === 4);
});

test("a project from the previous version learns about the other sounds", async () => {
  answerDialog(project);
  await blur();
  await page.keyboard.press("Control+KeyS");
  await page.waitForFunction(() => document.title.length >= 0 && !document.querySelector("[aria-label='ยังไม่บันทึก']"));
  let saved;
  for (let i = 0; i < 100 && !saved; i++) {
    try {
      saved = JSON.parse(readFileSync(project, "utf8"));
    } catch {
      await page.waitForTimeout(50);
    }
  }
  assert.equal(saved.schemaVersion, 11);
  // เหมือนไฟล์รุ่น 8: รู้จักเสียงแรกเท่านั้น
  saved.schemaVersion = 8;
  delete saved.project.media[0].info.moreAudio;
  saved.project.tracks = saved.project.tracks.slice(0, 2);
  const old = join(work, "รุ่นก่อน.rvproj");
  writeFileSync(old, JSON.stringify(saved));
  answerDialog(old);
  await button("เปิดโปรเจกต์").click();
  await waitClips({ "ภาพ 1": [PICTURE], "เสียง 1": [[0, 60, ONE]] });
  await menu(clip("ภาพ 1"), "ใช้เสียงทุกแทร็ก");
  await waitClips(all);
});

test("the exported file has the chosen sounds and nothing else", async () => {
  await menu(clip("ภาพ 1"), "Game");
  await waitClips({ ...all, "เสียง 1": [] });
  await blur();
  await page.keyboard.press("Control+KeyE");
  await page.waitForFunction(() => document.querySelector("dialog button[type=submit]")?.disabled === false, null, { timeout: 30_000 });
  answerDialog(output);
  await page.locator("dialog button[type=submit]").click();
  await page.getByText("ส่งออกเสร็จแล้ว").first().waitFor({ timeout: 60_000 });
  const level = (hz) => {
    const pcm = execFileSync(ffmpeg, ["-v", "error", "-i", output, "-ac", "1", "-ar", "48000", "-f", "f32le", "-"], { maxBuffer: 1 << 26 });
    const samples = new Float32Array(pcm.buffer.slice(pcm.byteOffset, pcm.byteOffset + 48_000 * 4));
    let [re, im] = [0, 0];
    samples.forEach((s, i) => {
      re += s * Math.cos((2 * Math.PI * hz * i) / 48_000);
      im += s * Math.sin((2 * Math.PI * hz * i) / 48_000);
    });
    return (2 * Math.hypot(re, im)) / samples.length;
  };
  const [game, mic, third] = [400, 1000, 2500].map(level);
  assert.ok(game < 0.002 && mic > 0.08 && third > 0.08, `${game} ${mic} ${third}`);
});
