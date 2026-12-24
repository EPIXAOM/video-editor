import { expect, test } from "vitest";
import type { MediaRef } from "../generated/MediaRef";
import { formatDuration, formatFrameRate, formatSize, TICKS_PER_SECOND } from "../services/format";
import { NO_FILTER, nextSelection, visibleMedia } from "./mediaList";

function media(name: string, seconds: number | null, kind: MediaRef["info"]["kind"]): MediaRef {
  const duration = seconds === null ? null : seconds * TICKS_PER_SECOND;
  const info = { kind, container: "", duration, video: null, audio: null };
  return { id: name, path: `C:\\งาน\\${name}`, sizeBytes: 1, fingerprint: "", info };
}
const list = [
  media("คลิป 10.mp4", 5, "video"),
  media("คลิป 2.mp4", 9, "video"),
  media("Logo.png", null, "image"),
];
const names = (items: MediaRef[]) => items.map((m) => m.id);

test("search ignores case and folder names, sort is natural", () => {
  expect(names(visibleMedia(list, "LOGO", "added"))).toEqual(["Logo.png"]);
  expect(names(visibleMedia(list, "งาน", "added"))).toEqual([]);
  expect(names(visibleMedia(list, "คลิป", "name"))).toEqual(["คลิป 2.mp4", "คลิป 10.mp4"]);
  expect(names(visibleMedia(list, "", "duration"))[0]).toBe("คลิป 2.mp4");
  expect(names(visibleMedia(list, "", "added"))).toEqual(names(list));
});

test("selection behaves like Explorer", () => {
  const order = ["a", "b", "c", "d"];
  const plain = { ctrl: false, shift: false };
  expect([...nextSelection(order, new Set(["a"]), "a", "c", plain)]).toEqual(["c"]);
  expect([...nextSelection(order, new Set(["d"]), "d", "b", { ctrl: false, shift: true })]).toEqual(["b", "c", "d"]);
  const toggled = nextSelection(order, new Set(["a", "b"]), "b", "a", { ctrl: true, shift: false });
  expect([...toggled]).toEqual(["b"]);
});

test("formatting", () => {
  expect(formatDuration(3725 * TICKS_PER_SECOND)).toBe("1:02:05");
  expect(formatDuration(5 * TICKS_PER_SECOND)).toBe("0:05");
  expect(formatFrameRate({ num: 30000, den: 1001 })).toBe("29.97");
  expect(formatFrameRate({ num: 25, den: 1 })).toBe("25");
  expect(formatSize(1_500_000)).toBe("1.5 MB");
});

test("filters combine, and portrait video counts by its short side", () => {
  const video = (id: string, seconds: number, width: number, height: number, num: number, den = 1) => {
    const item = media(id, seconds, "video");
    return { ...item, info: { ...item.info, video: { codec: "", width, height, frameRate: { num, den }, pixelFormat: "" } } };
  };
  const all = [
    video("phone", 10, 1080, 1920, 30), video("small", 30, 640, 480, 25),
    video("4k", 700, 3840, 2160, 30000, 1001), ...list,
  ];
  const show = (filter: Partial<typeof NO_FILTER>) => names(visibleMedia(all, "", "added", { ...NO_FILTER, ...filter }));
  expect(show({ size: "fhd" })).toEqual(["phone", "4k"]);
  expect(show({ size: "uhd" })).toEqual(["4k"]);
  expect(show({ size: "sd" })).toEqual(["small"]);
  expect(show({ length: "s", kind: "video", rate: "30" })).toEqual(["phone"]);
  expect(show({ length: "m" })).toEqual(["small"]);
  expect(show({ rate: "29.97" })).toEqual(["4k"]);
  expect(show({ kind: "image" })).toEqual(["Logo.png"]);
});
