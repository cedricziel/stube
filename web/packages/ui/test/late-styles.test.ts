import { readdirSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { compile } from "svelte/compiler";
import { expect, it } from "vitest";

const src = resolve(import.meta.dirname, "../src");
const read = (name: string): string => readFileSync(resolve(src, name), "utf8");
const late = readdirSync(src)
  .filter((name) => /\.(svelte|ts)$/.test(name))
  .flatMap((name) =>
    [...read(name).matchAll(/\bimport\(\s*"\.\/([^"]+\.svelte)"/g)].map(
      ([, component = ""]) => component,
    ),
  );

// An app's window copies the page's stylesheets when it mounts, so the rules of a component that
// loads later belong in the one that loads it, as in SharePanel.svelte.
it("a_component_that_loads_late_has_no_stylesheet_of_its_own", () => {
  expect(late).toContain("SharePanelBody.svelte");
  const styled = late.filter(
    (name) =>
      compile(read(name), { css: "external", filename: name }).css !== null,
  );
  expect(styled).toEqual([]);
});
