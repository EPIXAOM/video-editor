// รวมข้อความ license ของทุกอย่างที่แจกไปกับโปรแกรม ไว้ที่ dist/THIRD-PARTY.txt
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const TARGET = "x86_64-pc-windows-msvc";
const run = (cmd, args) => execFileSync(cmd, args, { cwd: root, maxBuffer: 1 << 28, encoding: "utf8" });
const texts = (dir) =>
  readdirSync(dir, { withFileTypes: true })
    .filter((f) => f.isFile() && /^(licen[sc]e|copying|notice|unlicense)/i.test(f.name))
    .map((f) => readFileSync(join(dir, f.name), "utf8").replaceAll("\r\n", "\n").trim());

// เฉพาะ crate ที่ลิงก์เข้าโปรแกรมจริง ไม่รวมเครื่องมือ build และ test
const shipped = new Set(
  run("cargo", ["tree", "-p", "video-editor", "-e", "normal,no-proc-macro", "--target", TARGET, "--prefix", "none", "-f", "{p}"])
    .split("\n").map((line) => line.split(" ").slice(0, 2).join(" ")).filter(Boolean),
);
const metadata = JSON.parse(run("cargo", ["metadata", "--format-version", "1", "--filter-platform", TARGET]));
const items = metadata.packages
  .filter((p) => p.source && shipped.has(`${p.name} v${p.version}`))
  .map((p) => ({ name: p.name, version: p.version, license: p.license, url: p.repository, texts: texts(dirname(p.manifest_path)) }));

const seen = new Set();
const addNpm = (names) => {
  for (const name of names) {
    const dir = join(root, "node_modules", name);
    if (seen.has(name) || !existsSync(dir)) continue;
    seen.add(name);
    const p = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
    items.push({ name, version: p.version, license: p.license, url: p.homepage, texts: texts(dir) });
    addNpm(Object.keys(p.dependencies ?? {}));
  }
};
const frontend = JSON.parse(readFileSync(join(root, "frontend/package.json"), "utf8"));
addNpm([...Object.keys(frontend.dependencies), "tailwindcss"]);

const line = "=".repeat(78);
const body = items
  .sort((a, b) => a.name.localeCompare(b.name))
  .map((i) => [line, `${i.name} ${i.version}`, `License: ${i.license}`, i.url, "", ...(i.texts.length ? i.texts : ["(no license file in the package)"])].filter((x) => x != null).join("\n"));
const ffmpeg = `This program runs FFmpeg n9.1 (commit 7b14643730) as a separate program.
FFmpeg is licensed under the GNU Lesser General Public License version 3; the text is in ffmpeg\\LICENSE.txt.
You may replace the files in the "ffmpeg" folder with your own build.
Source code: https://github.com/FFmpeg/FFmpeg/commit/7b14643730
Build scripts: https://github.com/BtbN/FFmpeg-Builds`;
mkdirSync(join(root, "dist"), { recursive: true });
writeFileSync(join(root, "dist/THIRD-PARTY.txt"), `THIRD-PARTY SOFTWARE\n\n${ffmpeg}\n\n${body.join("\n\n")}\n`.replaceAll("\n", "\r\n"));
const without = items.filter((i) => i.texts.length === 0).map((i) => `${i.name} (${i.license})`);
console.log(`${items.length} components, ${without.length} without a license file: ${without.join(", ")}`);
