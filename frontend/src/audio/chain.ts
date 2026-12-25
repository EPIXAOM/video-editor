import type { AudioFilter } from "../generated/AudioFilter";
import type { FilterSpec } from "../generated/FilterSpec";
import type { TimelineCommand } from "../generated/TimelineCommand";

/** ตรงกับ MAX_FILTERS ใน crates/core/src/audio.rs */
export const MAX_FILTERS = 32;

const renewed = (filters: AudioFilter[]) => filters.map((f) => ({ ...f, id: crypto.randomUUID() }));

/** ผลของคำสั่ง Filter กับรายการที่ไม่ได้อยู่ในโปรเจกต์ ผลต้องเหมือนกับที่ Rust ทำกับ track */
export function editChain(filters: AudioFilter[], command: TimelineCommand, specs: FilterSpec[]): AudioFilter[] {
  const change = (id: string, next: (f: AudioFilter) => AudioFilter) => filters.map((f) => (f.id === id ? next(f) : f));
  const defaults = (kind: string) => Object.fromEntries(specs.find((s) => s.kind === kind)?.params.map((p) => [p.key, p.default]) ?? []);
  switch (command.type) {
    case "addFilter":
      return [...filters, { id: crypto.randomUUID(), kind: command.kind, enabled: true, params: defaults(command.kind) }].slice(0, MAX_FILTERS);
    case "applyFilters":
      return [...(command.replace ? [] : filters), ...renewed(command.filters)].slice(0, MAX_FILTERS);
    case "removeFilter":
      return filters.filter((f) => f.id !== command.filter);
    case "setFilterEnabled":
      return change(command.filter, (f) => ({ ...f, enabled: command.enabled }));
    case "setFilterParams":
      return change(command.filter, (f) => ({
        ...f, params: { ...(command.reset ? defaults(f.kind) : f.params), ...Object.fromEntries(command.values) },
      }));
    case "moveFilter": {
      const moved = filters.find((f) => f.id === command.filter);
      if (!moved) return filters;
      const rest = filters.filter((f) => f !== moved);
      const to = Math.max(0, Math.min(rest.length, command.to));
      return [...rest.slice(0, to), moved, ...rest.slice(to)];
    }
    default:
      return filters;
  }
}
