import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { compile } from "svelte/compiler";
import { describe, expect, it } from "vitest";

const source = (name: string): string =>
  readFileSync(resolve(import.meta.dirname, "../src", name), "utf8");

const css = (name: string): string | null =>
  compile(source(name), {
    generate: "client",
    css: "external",
    filename: name,
  }).css?.code ?? null;

describe("SharePanel styles", () => {
  it("the_wrapper_carries_the_rules_the_body_needs", () => {
    const rules = css("SharePanel.svelte") ?? "";
    for (const selector of [".sharing", ".who", ".meta", ".note", ".create"]) {
      expect(rules).toContain(selector);
    }
  });
});
