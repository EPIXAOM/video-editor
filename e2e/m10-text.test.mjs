// M10: ข้อความในโปรแกรมจริง: วาง พิมพ์ไทย จัดรูปแบบ แบบข้อความ Animation ลากบนจอ และฟอนต์ที่หายไป
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, clipTab, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const project = join(work, "ข้อความ.rvproj");
const WORDS = "ที่ น้ำ ปั้น กู้";
let app;
let page;
const button = (name, scope = page) => scope.getByRole("button", { name, exact: true });
const field = (name) => page.getByLabel(name, { exact: true });
const content = () => field("เนื้อหาข้อความ");
const clips = () => page.locator("[role=option][data-start]").filter({ has: page.locator("svg.lucide-type") });
const shot = (name) => process.env.VE_SHOTS && page.screenshot({ path: join(process.env.VE_SHOTS, `${name}.png`) });
const blur = () => page.evaluate(() => document.activeElement?.blur());

async function waitFor(check, what) {
  for (let i = 0; i < 100; i++) {
    if (await check()) return;
    await page.waitForTimeout(50);
  }
  await shot(`fail-${what.replaceAll(/\W+/g, "-")}`);
  assert.fail(what);
}
const reads = (name, wanted) => waitFor(async () => Number(await field(name).inputValue()) === wanted, `${name} = ${wanted}`);
async function type(name, v) {
  await field(name).fill(String(v));
  await field(name).press("Enter");
  await reads(name, v);
}
async function undo() {
  await blur();
  await page.keyboard.press("Control+Z");
}
/** ภาพบนจอหลังหยุดเปลี่ยน ไม่รวมกรอบสำหรับลาก */
async function picture() {
  const canvas = page.locator("section[aria-label='จอภาพ'] canvas");
  let last = "";
  for (let i = 0; i < 40; i++) {
    const png = await canvas.screenshot({ style: "[data-testid=transform-box] { visibility: hidden }" });
    const now = png.toString("base64");
    if (now === last) {
      return page.evaluate(async (png) => {
        const image = new Image();
        image.src = `data:image/png;base64,${png}`;
        await image.decode();
        const copy = new OffscreenCanvas(320, 180).getContext("2d");
        copy.drawImage(image, 0, 0, 320, 180);
        return [...copy.getImageData(0, 0, 320, 180).data].filter((_, i) => i % 4 !== 3);
      }, now);
    }
    last = now;
    await page.waitForTimeout(80);
  }
  assert.fail("the picture never settled");
}
const box = () => page.getByTestId("transform-box").locator("polygon").boundingBox();

before(async () => {
  resetWork();
  const path = join(work, "พื้น.mp4");
  execFileSync(ffmpeg, ["-v", "error", "-f", "lavfi", "-i", "color=0x305070:s=1280x720:r=30:d=6", "-c:v", "libopenh264", path]);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [path]);
  await page.getByText("เพิ่ม 1 ไฟล์").waitFor();
  await page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button").first().dblclick();
  await page.locator("[role=option][data-start]").first().waitFor();
  await blur();
  await page.keyboard.press("Shift+KeyZ");
  await page.keyboard.press("Home");
});
after(() => app?.crash());

test("T adds a text above the picture, ready for typing Thai", async () => {
  await page.keyboard.press("KeyT");
  await waitFor(async () => (await clips().count()) === 1, "one text clip");
  await waitFor(() => content().evaluate((e) => e === document.activeElement), "the text field has focus");
  await page.keyboard.type(WORDS);
  await waitFor(async () => (await clips().first().textContent()) === WORDS, "the clip shows the words");
  assert.equal(await clips().first().getAttribute("data-end"), "150");
  // อยู่บน track ที่สูงกว่าวิดีโอ
  const video = page.locator("[role=option][data-start]").filter({ hasText: "พื้น" }).first();
  assert.ok((await clips().first().boundingBox()).y < (await video.boundingBox()).y);
  await shot("text-typed");
  // คีย์ลัดของโปรแกรมไม่ทำงานระหว่างพิมพ์ และการพิมพ์ทั้งครั้งเลิกทำได้ทีเดียว
  await undo();
  await waitFor(async () => (await content().inputValue()) === "ข้อความ", "typing is one undo step");
  await page.keyboard.press("Control+Y");
  await waitFor(async () => (await content().inputValue()) === WORDS, "redo");
});

test("every style changes the picture at once", async () => {
  let last = await picture();
  const changes = async (what, work) => {
    await work();
    let now;
    for (let i = 0; i < 20; i++) {
      now = await picture();
      if (now.some((v, i) => Math.abs(v - last[i]) > 12)) {
        last = now;
        return;
      }
    }
    await shot("fail-style");
    assert.fail(`${what} changed nothing`);
  };
  await changes("size", () => type("ขนาดตัวอักษร (px)", 170));
  await changes("bold", () => button("ตัวหนา").click());
  await changes("italic", () => button("ตัวเอียง").click());
  await changes("font", () => field("ฟอนต์").selectOption("Tahoma"));
  await changes("align", () => button("ชิดซ้าย").click());
  await changes("colour", () => field("สีตัวอักษร").fill("#ffcc00"));
  await changes("outline", () => type("ความหนาของขอบ (px)", 10));
  await changes("outline colour", () => field("สีขอบ").fill("#aa0033"));
  await changes("shadow", () => type("ความเข้มของเงา (%)", 90));
  await changes("shadow distance", () => type("ระยะห่างของเงา (px)", 30));
  await changes("background", () => type("ความทึบของพื้นหลัง (%)", 60));
  await changes("background colour", () => field("สีพื้นหลัง").fill("#ffffff"));
  await changes("rounded corners", () => type("มุมมนของพื้นหลัง (px)", 60));
  await clipTab(page, "ภาพ");
  await changes("position", () => type("แนวตั้ง (px)", 150));
  await changes("rotation", () => type("หมุน (°)", 10));
  await changes("opacity", () => type("ความทึบ (%)", 50));
  await shot("text-styled");
  await clipTab(page, "ข้อความ");
  for (const name of ["ตัวหนา", "ตัวเอียง", "ชิดซ้าย"]) assert.equal(await button(name).getAttribute("aria-pressed"), "true");
  await clipTab(page, "ภาพ");
  assert.equal(await page.getByRole("group", { name: "ตัดขอบ", exact: true }).count(), 0);
  assert.equal(await field("ความเร็วคลิป (%)").count(), 0);
});

test("the box on the monitor follows the letters, moves them, and opens the text", async () => {
  await undo();
  await undo();
  await waitFor(async () => Number(await field("หมุน (°)").inputValue()) === 0, "upright again");
  const before = await box();
  await clipTab(page, "ข้อความ");
  await type("ขนาดตัวอักษร (px)", 85);
  await waitFor(async () => (await box()).width < before.width * 0.75, "the box shrinks with the letters");
  const small = await box();
  await clipTab(page, "ภาพ");
  const [x, y] = [small.x + small.width / 2, small.y + small.height / 2];
  const was = Number(await field("แนวนอน (px)").inputValue());
  await page.mouse.move(x, y);
  await page.mouse.down();
  await page.mouse.move(x + 60, y - 30, { steps: 6 });
  await page.mouse.up();
  await waitFor(async () => Number(await field("แนวนอน (px)").inputValue()) > was + 50, "dragged to the right");
  await blur();
  const now = await box();
  await page.mouse.dblclick(now.x + now.width / 2, now.y + now.height / 2);
  await waitFor(() => content().evaluate((e) => e === document.activeElement), "double click edits the words");
  await blur();
});

test("animation plays in, rests, and plays out", async () => {
  // พื้นหลังไม่ถูกพิมพ์ทีละตัว จึงปิดเพื่อนับเฉพาะตัวอักษร
  await type("ความทึบของพื้นหลัง (%)", 0);
  await field("Animation ตอนเข้า").selectOption("type");
  await type("ความยาว Animation ตอนเข้า (s)", 1);
  await field("Animation ตอนออก").selectOption("fade");
  const ink = async (frames) => {
    await blur();
    await page.keyboard.press("Home");
    for (let i = 0; i < frames; i++) await page.keyboard.press("ArrowRight");
    const p = await picture();
    const middle = (150 * 320 + 310) * 3;
    const paper = p.slice(middle, middle + 3);
    return p.filter((v, i) => Math.abs(v - paper[i % 3]) > 25).length;
  };
  const [half, full] = [await ink(12), await ink(35)];
  assert.ok(half < full, `typed ${half} then ${full}`);
  await shot("text-animation");
  await field("Animation ตอนเข้า").selectOption("none");
  await waitFor(async () => (await field("ความยาว Animation ตอนเข้า (s)").count()) === 0, "no length without a motion");
});

test("titles: place, restyle, save, rename and delete", async () => {
  await page.getByRole("tablist", { name: "รายการทางซ้าย" }).getByRole("tab", { name: "ข้อความ", exact: true }).click();
  const cards = (list) => page.getByRole("region", { name: list, exact: true }).getByRole("listitem");
  await waitFor(async () => (await cards("แบบสำเร็จรูป").count()) >= 7, "built-in titles");
  await shot("text-titles");
  await page.keyboard.press("Home");
  await button("วางข้อความแบบ ชื่อผู้พูด").click();
  await waitFor(async () => (await clips().count()) === 2, "a second text on a new track");
  await waitFor(() => content().evaluate((e) => e === document.activeElement), "ready to type");
  await page.keyboard.type("สมชาย ใจดี");
  await blur();
  await picture();
  await shot("text-lower-third");
  await button("บันทึกเป็นแบบข้อความ").click();
  await field("ชื่อ Preset").fill("ของช่อง");
  await button("บันทึก", page.getByRole("dialog")).click();
  await waitFor(async () => (await cards("แบบของฉัน").count()) === 1, "saved title");
  // ใช้รูปแบบอื่นกับข้อความเดิม เนื้อหาไม่เปลี่ยน
  await button("ใช้รูปแบบ ตัวเส้นขอบ กับข้อความที่เลือก").click();
  await reads("ความหนาของขอบ (px)", 12);
  assert.equal(await content().inputValue(), "สมชาย ใจดี");
  await button("ใช้รูปแบบ ของช่อง กับข้อความที่เลือก").click();
  await reads("ความหนาของขอบ (px)", 0);
  await button("เปลี่ยนชื่อแบบ ของช่อง").click();
  await field("ชื่อ Preset").fill("รายการเรา");
  await button("เปลี่ยนชื่อ", page.getByRole("dialog")).click();
  await button("ลบแบบ รายการเรา").click();
  await button("ลบ Preset นี้").click();
  await waitFor(async () => (await cards("แบบของฉัน").count()) === 0, "deleted title");
});

test("texts can be cut, copied and edited together", async () => {
  await blur();
  await page.keyboard.press("Home");
  for (let i = 0; i < 40; i++) await page.keyboard.press("ArrowRight");
  await page.keyboard.press("KeyS");
  await waitFor(async () => (await clips().count()) === 3, "split in two");
  await undo();
  await waitFor(async () => (await clips().count()) === 2, "whole again");
  await page.keyboard.press("Control+KeyC");
  await page.keyboard.press("End");
  await page.keyboard.press("Control+KeyV");
  await waitFor(async () => (await clips().count()) === 3, "pasted");
  await clips().nth(0).click({ position: { x: 30, y: 12 } });
  await clips().nth(1).click({ position: { x: 30, y: 12 }, modifiers: ["Control"] });
  await page.getByText("มีผลกับข้อความทั้ง 2 คลิป", { exact: false }).waitFor();
  await type("ขนาดตัวอักษร (px)", 77);
  await blur();
  await clips().nth(1).click({ position: { x: 30, y: 12 } });
  await reads("ขนาดตัวอักษร (px)", 77);
});

test("a font that is gone is announced everywhere it matters and the project still works", async () => {
  answerDialog(project);
  await blur();
  await page.keyboard.press("Control+S");
  await page.getByText("บันทึกแล้ว").waitFor();
  const saved = JSON.parse(readFileSync(project, "utf8"));
  assert.equal(saved.schemaVersion, 11);
  const other = join(work, "ฟอนต์หาย.rvproj");
  writeFileSync(other, JSON.stringify(saved, (key, v) => (key === "font" ? "ฟอนต์ของเครื่องอื่น" : v)));
  await button("หน้าแรก").click();
  answerDialog(other);
  await button("เปิดโปรเจกต์").click();
  await page.getByText(/ไม่พบฟอนต์ ฟอนต์ของเครื่องอื่น ในเครื่องนี้ ข้อความที่ใช้จะแสดงด้วย Leelawadee UI แทน/).waitFor();
  assert.equal(await clips().count(), 3);
  assert.match(await clips().first().getAttribute("title"), /ไม่พบฟอนต์ ฟอนต์ของเครื่องอื่น/);
  await clips().first().click({ position: { x: 30, y: 12 } });
  await page.getByRole("alert").filter({ hasText: "ติดตั้งฟอนต์นี้หรือเลือกฟอนต์อื่น" }).waitFor();
  await shot("text-missing-font");
  await page.keyboard.press("Control+E");
  await page.getByRole("alert").filter({ hasText: "จะส่งออกด้วย Leelawadee UI แทน" }).waitFor();
  await shot("text-missing-export");
  await button("ปิด", page.getByRole("dialog")).click();
  await field("ฟอนต์").selectOption("Tahoma");
  await waitFor(async () => !/ไม่พบฟอนต์/.test(await clips().first().getAttribute("title")), "the warning goes away");

  // ไฟล์รุ่น 7 ซึ่งยังไม่มีข้อความ เปิดได้เหมือนเดิม
  const old = join(work, "รุ่นก่อน.rvproj");
  const before = structuredClone(saved);
  before.schemaVersion = 7;
  for (const track of before.project.tracks) track.clips = track.clips.filter((c) => !c.text);
  writeFileSync(old, JSON.stringify(before));
  await button("หน้าแรก").click();
  await button("ไม่บันทึก").click();
  answerDialog(old);
  await button("เปิดโปรเจกต์").click();
  await page.locator("[role=option][data-start]").first().waitFor();
  assert.equal(await clips().count(), 0);
  assert.equal(await page.locator("[role=option][data-start]").count(), 1);
});
