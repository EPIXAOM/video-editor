import { describe, expect, it, test } from "vitest";
import type { Clip } from "../generated/Clip";
import type { Project } from "../generated/Project";
import {
  clipName, clipUnder, copyItems, formatTimecode, itemsSpan, linkedIds, moveMarker, placeMarker, rulerStep, snap, parseTimecode, markerName,
} from "./geometry";

const FPS30 = { num: 30, den: 1 };
const clip = (id: string, start: number, duration: number, link: string | null = null): Clip => ({
  id, start, duration, link, mediaId: "m", sourceIn: 0, speed: 100,
});
const project = {
  tracks: [
    { id: "v", name: "v", kind: "visual", clips: [clip("a", 0, 100, "x"), clip("b", 100, 150)] },
    { id: "s", name: "s", kind: "audio", clips: [clip("a2", 0, 100, "x")] },
  ],
} as unknown as Project;

test("timecode", () => {
  expect(formatTimecode(0, FPS30)).toBe("00:00:00:00");
  expect(formatTimecode(30 * 3661 + 29, FPS30)).toBe("01:01:01:29");
  expect(formatTimecode(30, { num: 30000, den: 1001 })).toBe("00:00:01:00");
});

test("ruler labels never collide", () => {
  for (const scale of [0.002, 0.05, 1, 5, 24]) {
    expect(rulerStep(scale, FPS30) * scale).toBeGreaterThanOrEqual(96);
  }
});

test("snapping uses the closest edge", () => {
  expect(snap(97, [0, 50], [100, 300], 5)).toEqual({ frame: 100, at: 100 });
  expect(snap(248, [0, 50], [100, 300], 5)).toEqual({ frame: 250, at: 300 });
  expect(snap(80, [0, 50], [100, 300], 5)).toEqual({ frame: 80, at: null });
});

test("linked clips are found from either side", () => {
  expect(linkedIds(project, "a2")).toEqual(["a", "a2"]);
  expect(linkedIds(project, "b")).toEqual(["b"]);
});

test("markers match where the editor will insert", () => {
  expect(moveMarker(project, "b", 20)).toBe(0);
  expect(moveMarker(project, "b", 50)).toBe(100);
  expect(moveMarker(project, "b", 400)).toBeNull();
  expect(moveMarker(project, "a", 80)).toBe(250);
  expect(moveMarker(project, "a", 20)).toBe(100);
  expect(placeMarker(project.tracks, 20)).toBe(0);
  expect(placeMarker(project.tracks, 180)).toBe(250);
  expect(placeMarker(project.tracks, 300)).toBe(300);
});

test("copying takes linked clips along and counts from the first clip", () => {
  const items = copyItems(project, new Set(["a2", "b"]));
  expect(items.map((i) => [i.track, i.offset, i.duration, i.link])).toEqual([
    ["v", 0, 100, "x"], ["v", 100, 150, null], ["s", 0, 100, "x"],
  ]);
  expect(itemsSpan(items)).toBe(250);
  const looks = {
    transform: { opacity: { value: 50 } }, effects: [{ id: "e", kind: "blur" }], transitions: { start: { kind: "wipe", duration: 9, params: {} } },
  };
  const styled = { tracks: [{ id: "v", kind: "visual", clips: [{ ...clip("a", 0, 100), ...looks }] }] } as unknown as Project;
  expect(copyItems(styled, new Set(["a"]))[0]).toMatchObject(looks);
});

test("keyboard ripple trim prefers the chosen clip under the playhead", () => {
  expect(clipUnder(project, 50, new Set())?.id).toBe("a");
  expect(clipUnder(project, 50, new Set(["a2"]))?.id).toBe("a2");
  expect(clipUnder(project, 400, new Set())).toBeUndefined();
});

test("a text clip is named after its first line and is copied with its style", () => {
  const text = { content: "\n  ที่ น้ำ \nกู้", bold: true } as NonNullable<Clip["text"]>;
  const title: Clip = { ...clip("t", 10, 50), text };
  const written = { media: [], tracks: [{ id: "v", kind: "visual", clips: [title] }] } as unknown as Project;
  expect(clipName(written, title)).toBe("ที่ น้ำ");
  expect(clipName(written, { ...title, text: { ...text, content: " " } })).toBe("(ข้อความว่าง)");
  expect(copyItems(written, new Set(["t"]))[0]?.text).toEqual(text);
});

describe("timecode and markers", () => {
  const rate = { num: 30000, den: 1001 };

  it("reads back what it shows, and fills from the smallest unit", () => {
    for (const frame of [0, 29, 30, 1799, 108_000, 987_654]) expect(parseTimecode(formatTimecode(frame, rate), rate)).toBe(frame);
    expect(parseTimecode("5:12", rate)).toBe(162);
    expect(parseTimecode(" 1:00:00 ", rate)).toBe(1800);
    for (const bad of ["", "a", "1:-2", "1:2:3:4:5", "1::2"]) expect(parseTimecode(bad, rate)).toBeNull();
  });

  it("names markers by their place in time unless they have a name", () => {
    const marker = (id: string, length: number, name = "") => ({ id, start: 0, length, name, color: "blue" }) as const;
    const all = [marker("a", 0), marker("b", 30), marker("c", 0, "จุดพีค")];
    expect(all.map((m) => markerName(m, all))).toEqual(["Marker 1", "ช่วง 2", "จุดพีค"]);
  });
});
