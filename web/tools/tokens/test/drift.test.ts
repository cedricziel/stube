import { expect, it } from "vitest";
import { staleOutputs } from "../src/check.ts";

it("names_stale_output", () => {
  const expected = new Map([
    ["a.css", "x"],
    ["b.ts", "y"],
  ]);
  const onDisk: Record<string, string | undefined> = {
    "a.css": "x",
    "b.ts": "old",
  };
  expect(staleOutputs(expected, (path) => onDisk[path])).toEqual(["b.ts"]);
  expect(staleOutputs(expected, () => undefined)).toEqual(["a.css", "b.ts"]);
});
