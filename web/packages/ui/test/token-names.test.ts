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

const unknown = (component: string, known: Set<string>): string[] => {
  const own = names(component, /style:(--[\w-]+)=/g);
  const used = names(component, /var\((--[\w-]+)\s*[,)]/g);
  return [...used].filter((name) => !known.has(name) && !own.has(name));
};

it("every_token_a_component_uses_exists", () => {
  const known = names(read(tokens, ".css"), /(--[\w-]+)\s*:/g);
  const components = readdirSync(ui).filter((name) => name.endsWith(".svelte"));
  expect(components.length).toBeGreaterThan(0);
  expect(known.size).toBeGreaterThan(0);
  expect(
    components.flatMap((name) =>
      unknown(readFileSync(resolve(ui, name), "utf8"), known).map(
        (token) => `${name}: ${token}`,
      ),
    ),
  ).toEqual([]);
});

it("a_property_counts_only_in_the_component_that_sets_it", () => {
  const known = new Set(["--ink"]);
  const uses = "a { color: var(--ink); background: var(--tint); }";
  expect(unknown(`<a style:--tint={tint}></a> ${uses}`, known)).toEqual([]);
  expect(unknown(uses, known)).toEqual(["--tint"]);
});
