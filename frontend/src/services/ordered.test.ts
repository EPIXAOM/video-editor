import { expect, test } from "vitest";
import { afterEdits, ordered } from "./ordered";

const later = (ms: number) => new Promise((done) => setTimeout(done, ms));

test("work is done in the order it was asked for, whatever each takes", async () => {
  const log: string[] = [];
  const slow = ordered(async () => {
    await later(20);
    log.push("slow");
    return 1;
  });
  const failing = ordered(async () => {
    log.push("failing");
    throw new Error("no");
  });
  const saved = afterEdits(async () => {
    await later(30);
    log.push("saved");
  });
  const quick = ordered(async () => void log.push("quick"));
  await expect(failing).rejects.toThrow("no");
  expect(await slow).toBe(1);
  await Promise.all([quick, saved]);
  expect(log).toEqual(["slow", "failing", "quick", "saved"]);
});
