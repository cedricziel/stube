import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, it } from "vitest";

const ui = resolve(import.meta.dirname, "../src");
const tokens = resolve(import.meta.dirname, "../../tokens/dist");
const read = (folder: string, end: string): string =>
  readdirSync(folder)
    .filter((name) => name.endsWith(end))
    .map((name) => readFileSync(resolve(folder, name), "utf8"))
    .join("\n");
const names = (text: string, pattern: RegExp): Set<string> =>
  new Set(Array.from(text.matchAll(pattern), (match) => match[1] ?? ""));

it("every_token_a_component_uses_exists", () => {
  const known = names(read(tokens, ".css"), /(--[\w-]+)\s*:/g);
  const used = names(read(ui, ".svelte"), /var\((--[\w-]+)\s*[,)]/g);
  expect(used.size).toBeGreaterThan(0);
  expect([...used].filter((name) => !known.has(name))).toEqual([]);
});
