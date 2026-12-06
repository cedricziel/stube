import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";
import * as ui from "../src/index.ts";

const matches = (text: string, pattern: RegExp): string[] =>
  [...text.matchAll(pattern)].map((match) => match[1] ?? "");

const root = resolve(import.meta.dirname, "../../../..");
const skill = readFileSync(
  resolve(root, ".claude/skills/stube-ui/SKILL.md"),
  "utf8",
).replace(/\r\n/g, "\n");
const tokens = new Set(
  matches(
    readFileSync(resolve(root, "web/packages/tokens/dist/tokens.css"), "utf8"),
    /^\s*(--[\w-]+):/gm,
  ),
);

function section(heading: string): string {
  const start = skill.indexOf(`\n## ${heading}\n`);
  if (start === -1) throw new Error(`SKILL.md has no "## ${heading}" section`);
  const end = skill.indexOf("\n## ", start + 1);
  return skill.slice(start, end === -1 ? undefined : end);
}

describe("stube-ui skill", () => {
  const components = matches(
    section("Shared web components"),
    /^\| `([A-Z]\w+)`/gm,
  );

  it("names_only_components_that_exist", () => {
    expect(components.length).toBeGreaterThan(0);
    expect(components.filter((name) => !(name in ui))).toEqual([]);
  });

  it("lists_every_component", () => {
    const exported = Object.entries(ui)
      .filter(
        ([name, value]) => /^[A-Z]/.test(name) && typeof value === "function",
      )
      .map(([name]) => name);
    expect(exported.filter((name) => !components.includes(name))).toEqual([]);
  });

  it("names_only_tokens_that_exist", () => {
    const named = matches(
      ["Shared web components", "Token roles", "Accessibility checklist"]
        .map(section)
        .join("\n"),
      /`(?:var\()?(--[a-z][a-z0-9-]*)/g,
    );
    expect(named.length).toBeGreaterThan(0);
    expect(named.filter((name) => !tokens.has(name))).toEqual([]);
  });
});
