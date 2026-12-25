import { describe, expect, it } from "vitest";
import type { AudioFilter } from "../generated/AudioFilter";
import type { FilterSpec } from "../generated/FilterSpec";
import { MAX_FILTERS, editChain } from "./chain";

const param = (key: string, initial: number) => ({ key, default: initial });
const specs = [
  { kind: "gain", params: [param("gain", 0)] },
  { kind: "highPass", params: [param("frequency", 80), param("slope", 1)] },
] as unknown as FilterSpec[];
const start = (): AudioFilter[] => [
  { id: "a", kind: "gain", enabled: true, params: { gain: 3 } },
  { id: "b", kind: "highPass", enabled: true, params: { frequency: 120, slope: 0 } },
];
const ids = (filters: AudioFilter[]) => filters.map((f) => f.id);

describe("editChain", () => {
  it("adds a filter with its default values and a new id", () => {
    const next = editChain(start(), { type: "addFilter", track: null, kind: "highPass" }, specs);
    expect(next[2]).toMatchObject({ kind: "highPass", enabled: true, params: { frequency: 80, slope: 1 } });
    expect(new Set(ids(next)).size).toBe(3);
  });

  it("moves, removes and switches filters", () => {
    expect(ids(editChain(start(), { type: "moveFilter", track: null, filter: "a", to: 1 }, specs))).toEqual(["b", "a"]);
    expect(ids(editChain(start(), { type: "moveFilter", track: null, filter: "b", to: 0 }, specs))).toEqual(["b", "a"]);
    expect(ids(editChain(start(), { type: "removeFilter", track: null, filter: "a" }, specs))).toEqual(["b"]);
    expect(editChain(start(), { type: "setFilterEnabled", track: null, filter: "a", enabled: false }, specs)[0]?.enabled).toBe(false);
  });

  it("changes only the given values, and a reset starts from the defaults", () => {
    const set = (reset: boolean) =>
      editChain(start(), { type: "setFilterParams", track: null, filter: "b", values: [["slope", 2]], reset }, specs)[1]?.params;
    expect(set(false)).toEqual({ frequency: 120, slope: 2 });
    expect(set(true)).toEqual({ frequency: 80, slope: 2 });
  });

  it("applies a preset with new ids, replacing or appending, up to the limit", () => {
    const apply = (filters: AudioFilter[], replace: boolean) =>
      editChain(start(), { type: "applyFilters", track: null, filters, replace }, specs);
    const replaced = apply(start(), true);
    expect(replaced.map((f) => f.kind)).toEqual(["gain", "highPass"]);
    expect(ids(replaced)).not.toContain("a");
    expect(apply(start(), false)).toHaveLength(4);
    expect(apply(Array.from({ length: MAX_FILTERS }, () => start()[0] as AudioFilter), false)).toHaveLength(MAX_FILTERS);
  });
});
