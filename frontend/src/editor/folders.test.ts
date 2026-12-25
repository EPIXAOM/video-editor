import { describe, expect, it } from "vitest";
import type { Folder } from "../generated/Folder";
import type { MediaRef } from "../generated/MediaRef";
import { binFoldersOf, chosenFiles, contents, destinations, filesIn, innerFolders, nearestBinFolder, pathTo, treeOf } from "./folders";

const folder = (id: string, parent: string | null, media: string[] = []): Folder => ({ id, name: id, parent, media });
const media = ["1", "2", "3", "4"].map((id) => ({ id }) as MediaRef);
const tree = treeOf([folder("วัน 10", "ทริป"), folder("วัน 2", "ทริป", ["2", "3"]), folder("ทริป", null, ["1"]), folder("เพลง", null)]);
const ids = (items: { id: string }[]) => items.map((i) => i.id);

describe("folders", () => {
  it("shows one level, in natural name order", () => {
    const top = contents(tree, media, null, false);
    expect([ids(top.folders), ids(top.media)]).toEqual([["ทริป", "เพลง"], ["4"]]);
    const trip = contents(tree, media, "ทริป", false);
    expect([ids(trip.folders), ids(trip.media)]).toEqual([["วัน 2", "วัน 10"], ["1"]]);
  });

  it("searches everything below the open folder", () => {
    expect(ids(contents(tree, media, null, true).media)).toEqual(["1", "2", "3", "4"]);
    const trip = contents(tree, media, "ทริป", true);
    expect([ids(trip.folders), ids(trip.media)]).toEqual([["วัน 2", "วัน 10"], ["1", "2", "3"]]);
  });

  it("knows the way to a folder and how much is in it", () => {
    expect(ids(pathTo(tree, "วัน 2"))).toEqual(["ทริป", "วัน 2"]);
    expect(pathTo(tree, null)).toEqual([]);
    expect(pathTo(tree, "ไม่มี")).toEqual([]);
    expect(ids(innerFolders(tree, null))).toEqual(["ทริป", "วัน 2", "วัน 10", "เพลง"]);
    expect([filesIn(tree, "ทริป"), filesIn(tree, "เพลง")]).toEqual([3, 0]);
  });

  it("never offers to move a folder into itself", () => {
    expect(ids(destinations(tree, new Set(["ทริป"]), null))).toEqual(["เพลง"]);
    expect(ids(destinations(tree, new Set(), "วัน 2"))).toEqual(["ทริป", "วัน 10", "เพลง"]);
  });
});

describe("folders of a Smart Bin", () => {
  const files = ["a.mp4", "ทริป\\b.mp4", "ทริป\\วัน 1\\c.mp4", "ทริป\\วัน 1\\d.mp4", "เพลง\\e.mp3"].map((p) => ({ id: p.at(-5), path: `C:\\กล้อง\\${p}` }) as MediaRef);
  const folders = binFoldersOf(files, "C:\\กล้อง");
  const bin = treeOf(folders);
  const [trip, day] = ["c:\\กล้อง\\ทริป", "c:\\กล้อง\\ทริป\\วัน 1"];

  it("follow the paths, also for a whole drive", () => {
    expect(contents(bin, files, null, false).folders.map((f) => f.name)).toEqual(["ทริป", "เพลง"]);
    expect(contents(bin, files, day, false).media.map((m) => m.id)).toEqual(["c", "d"]);
    const drive = binFoldersOf([{ id: "1", path: "D:\\DCIM\\1.mp4" } as MediaRef], "D:\\");
    expect(drive.map((f) => [f.name, f.parent, f.media])).toEqual([["DCIM", null, ["1"]]]);
  });

  it("fall back to the nearest folder that still exists", () => {
    expect(nearestBinFolder(folders, day)).toBe(day);
    expect(nearestBinFolder(folders, `${trip}\\หายไป\\ลึก`)).toBe(trip);
    expect(nearestBinFolder([], day)).toBeNull();
    expect(nearestBinFolder(folders, null)).toBeNull();
  });

  it("are added with the names below what was chosen", () => {
    const one = chosenFiles(bin, files, new Set(["a"]), new Set([day]));
    expect(one).toEqual({ ids: ["a", "c", "d"], folders: [[], ["วัน 1"], ["วัน 1"]] });
    const both = chosenFiles(bin, files, new Set(["b"]), new Set([day, trip]));
    expect(both).toEqual({ ids: ["b", "c", "d"], folders: [["ทริป"], ["ทริป", "วัน 1"], ["ทริป", "วัน 1"]] });
  });
});
