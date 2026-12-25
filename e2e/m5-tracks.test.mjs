// หลาย track: ซ่อน, ล็อก, เปลี่ยนชื่อ, ย้ายข้าม track, เสียงของ track, ความสูงและเลื่อนแนวตั้ง
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { answerDialog, dropFiles, ffmpeg, launch, resetWork, work } from "./driver.mjs";

const red = join(work, "แดง.mp4");
const blue = join(work, "น้ำเงิน.mp4");
const project = join(work, "หลาย track.rvproj");
let app;
let page;

const button = (name) => page.getByRole("button", { name, exact: true });
const tile = (name) => page.locator("section[aria-label='ไฟล์ในโปรเจกต์'] li button", { hasText: name });
const lane = (name) => page.getByRole("listbox", { name, exact: true });
const header = (name) => page.getByRole("group", { name: `หัว ${name}`, exact: true });
const ranges = (name) =>
  lane(name).getByRole("option").evaluateAll((all) => all.map((c) => [+c.dataset.start, +c.dataset.end]));
const waitRanges = async (name, expected) => {
  const wanted = JSON.stringify(expected);
  for (let i = 0; i < 100; i++) {
    if (JSON.stringify(await ranges(name)) === wanted) return;
    await page.waitForTimeout(50);
  }
  assert.deepEqual(await ranges(name), expected, name);
};
const pressed = async (name, expected) => {
  await page.locator(`button[aria-label="${name}"][aria-pressed="${expected}"]`).waitFor();
  return expected;
};

async function drag(from, to) {
  await page.mouse.move(...from);
  await page.mouse.down();
  for (let i = 1; i <= 8; i++) {
    await page.mouse.move(from[0] + ((to[0] - from[0]) * i) / 8, from[1] + ((to[1] - from[1]) * i) / 8);
  }
  await page.mouse.up();
}

/** จุดบน Timeline ที่ตรงกับเฟรมนั้นใน track นั้น */
async function spot(name, frame) {
  const box = await lane(name).boundingBox();
  const x = await page.evaluate((f) => {
    const scroller = document.querySelector("[data-testid=timeline]");
    const clip = scroller.querySelector("[role=option]");
    const scale = clip.offsetWidth / (clip.dataset.end - clip.dataset.start);
    return scroller.getBoundingClientRect().left + (f + 0.3) * scale - scroller.scrollLeft;
  }, frame);
  return [x, box.y + box.height / 2];
}

/** สีตรงกลางจอภาพ */
async function colorOnScreen() {
  await page.waitForTimeout(300);
  const shot = (await page.locator("section[aria-label='จอภาพ'] canvas").screenshot()).toString("base64");
  return page.evaluate(async (data) => {
    const image = new Image();
    image.src = `data:image/png;base64,${data}`;
    await image.decode();
    const c = document.createElement("canvas");
    [c.width, c.height] = [image.width, image.height];
    const g = c.getContext("2d");
    g.drawImage(image, 0, 0);
    const [r, , b] = g.getImageData(c.width / 2, c.height / 2, 1, 1).data;
    return r > 150 && b < 100 ? "red" : b > 150 && r < 100 ? "blue" : `other ${r},${b}`;
  }, shot);
}

before(async () => {
  resetWork();
  const make = (color, output, sound) =>
    execFileSync(ffmpeg, [
      "-v", "error", "-f", "lavfi", "-i", `color=${color}:s=320x180:r=30:d=3`,
      ...(sound ? ["-f", "lavfi", "-i", "sine=f=440:d=3"] : []),
      "-c:v", "libopenh264", "-shortest", output,
    ]);
  make("red", red, true);
  make("blue", blue, false);
  app = await launch();
  page = app.page;
  await button("สร้างโปรเจกต์").click();
  await dropFiles(page, [red, blue]);
  await page.getByText("เพิ่ม 2 ไฟล์").waitFor();
  await tile("แดง").dblclick();
  await waitRanges("ภาพ 1", [[0, 90]]);
});
after(() => app?.crash());

test("a new picture track shows on top and can be hidden", async () => {
  await button("เพิ่ม track ภาพ").click();
  await header("ภาพ 2").waitFor();
  const from = await tile("น้ำเงิน").boundingBox();
  await drag([from.x + 30, from.y + 30], await spot("ภาพ 2", 0));
  await waitRanges("ภาพ 2", [[0, 90]]);
  await waitRanges("ภาพ 1", [[0, 90]]);
  await page.keyboard.press("Home");
  assert.equal(await colorOnScreen(), "blue");
  await button("ซ่อน ภาพ 2").click();
  await pressed("ซ่อน ภาพ 2", "true");
  assert.equal(await colorOnScreen(), "red");
  await page.keyboard.press("Control+Z");
  assert.equal(await colorOnScreen(), "blue");
});

test("clips on a locked track stay put", async () => {
  await button("ล็อก ภาพ 2").click();
  const clip = await lane("ภาพ 2").getByRole("option").boundingBox();
  await drag([clip.x + 20, clip.y + 10], [clip.x + 120, clip.y + 10]);
  await waitRanges("ภาพ 2", [[0, 90]]);
  await header("ภาพ 2").click({ button: "right" });
  assert.equal(await page.getByRole("menuitem", { name: /ลบ track/ }).isDisabled(), true);
  await page.keyboard.press("Escape");
  await button("ล็อก ภาพ 2").click();
  await pressed("ล็อก ภาพ 2", "false");
});

test("rename a track", async () => {
  await header("ภาพ 2").getByText("ภาพ 2").dblclick();
  const input = page.getByLabel("ชื่อใหม่ของ ภาพ 2");
  await input.fill("ข้อความ");
  await input.press("Enter");
  await header("ข้อความ").waitFor();
  await lane("ข้อความ").waitFor();
});

test("drag a clip up to another picture track, its sound follows in time", async () => {
  const clip = await lane("ภาพ 1").getByRole("option").boundingBox();
  const [x, y] = await spot("ข้อความ", 120);
  await drag([clip.x + 20, clip.y + 10], [x + 20, y]);
  await waitRanges("ภาพ 1", []);
  await waitRanges("ข้อความ", [[0, 90], [120, 210]]);
  await waitRanges("เสียง 1", [[120, 210]]);
});

test("mute, solo and volume of a sound track", async () => {
  await button("ปิดเสียง เสียง 1").click();
  await pressed("ปิดเสียง เสียง 1", "true");
  await button("เพิ่ม track เสียง").click();
  await button("Solo เสียง 2").click();
  await pressed("Solo เสียง 2", "true");
  const volume = page.getByLabel("ระดับเสียง เสียง 1");
  await volume.focus();
  for (let i = 0; i < 12; i++) await page.keyboard.press("ArrowLeft");
  await header("เสียง 1").getByText("-6.0 dB").waitFor();
  // Ctrl+Z ในช่องที่กำลังพิมพ์เป็นของช่องนั้น
  await volume.blur();
  await page.keyboard.press("Control+Z");
  await header("เสียง 1").getByText("-5.5 dB").waitFor();
});

test("track settings survive save and reopen", async () => {
  answerDialog(project);
  await page.keyboard.press("Control+S");
  await page.getByText("บันทึกแล้ว").waitFor();
  const saved = JSON.parse(readFileSync(project, "utf8"));
  assert.equal(saved.schemaVersion, 11);
  await button("หน้าแรก").click();
  await page.getByRole("button", { name: /หลาย track/ }).click();
  await header("ข้อความ").waitFor();
  await pressed("ปิดเสียง เสียง 1", "true");
  await pressed("Solo เสียง 2", "true");
  await header("เสียง 1").getByText("-5.5 dB").waitFor();
  await waitRanges("ข้อความ", [[0, 90], [120, 210]]);
});

test("taller tracks and scrolling down through many tracks", async () => {
  const before = (await lane("ข้อความ").boundingBox()).height;
  const edge = await header("ข้อความ").boundingBox();
  await drag([edge.x + 40, edge.y + edge.height - 1], [edge.x + 40, edge.y + edge.height + 39]);
  const after = (await lane("ข้อความ").boundingBox()).height;
  assert.ok(Math.abs(after - before - 40) <= 2, `${before} -> ${after}`);
  assert.ok(Math.abs((await header("ข้อความ").boundingBox()).height - after) <= 1);

  for (let i = 0; i < 6; i++) await button("เพิ่ม track ภาพ").click();
  await header("ภาพ 7").waitFor();
  const scroller = page.getByTestId("timeline");
  const sizes = await scroller.evaluate((e) => [e.scrollHeight, e.clientHeight]);
  assert.ok(sizes[0] > sizes[1], `${sizes}`);
  await scroller.hover();
  await page.keyboard.down("Shift");
  await page.mouse.wheel(0, 2000);
  await page.keyboard.up("Shift");
  await page.waitForTimeout(200);
  const lastHeader = await header("เสียง 2").boundingBox();
  const lastLane = await lane("เสียง 2").boundingBox();
  const view = await scroller.boundingBox();
  assert.ok(lastLane.y + lastLane.height <= view.y + view.height + 1, "last track is in view");
  assert.ok(Math.abs(lastHeader.y - lastLane.y) <= 1, `header ${lastHeader.y} lane ${lastLane.y}`);
});
