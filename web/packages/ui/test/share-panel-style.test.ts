import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { compile } from "svelte/compiler";
import { describe, expect, it } from "vitest";

const source = (name: string): string =>
  readFileSync(
    fileURLToPath(new URL(`../src/${name}`, import.meta.url)),
    "utf8",
  );

const css = (name: string): string | null =>
  compile(source(name), { generate: "client", css: "external", filename: name })
    .css?.code ?? null;

describe("SharePanel styles", () => {
  it("the_lazy_body_ships_no_stylesheet_of_its_own", () => {
    // A window copies the page's stylesheets when it mounts: a stylesheet that arrives with the
    // lazily loaded body would miss a window that is already open.
    expect(css("SharePanelBody.svelte")).toBeNull();
  });

  it("the_wrapper_carries_the_rules_the_body_needs", () => {
    const rules = css("SharePanel.svelte") ?? "";
    for (const selector of [".sharing", ".who", ".meta", ".note", ".create"]) {
      expect(rules).toContain(selector);
    }
  });
});
