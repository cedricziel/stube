// @vitest-environment node
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { beforeAll, describe, expect, it } from "vitest";
import { buildShell, type BuiltShell } from "./build.ts";

const specifiersFile = join(
  mkdtempSync(join(tmpdir(), "stube-specifiers-")),
  "shared-specifiers.json",
);
let shell: BuiltShell;

beforeAll(async () => {
  shell = await buildShell({ specifiersFile });
}, 120_000);

const importMap = (file: string) =>
  /<script type="importmap">(.*?)<\/script>/s.exec(shell.read(file))?.[1];

describe("share page", () => {
  it("is its own document with the shell's import map", () => {
    // One hash in the Content-Security-Policy has to cover both.
    expect(importMap("share.html")).toBe(importMap("index.html"));
    expect(shell.read("share.html")).not.toContain("manifest.webmanifest");
  });

  it("has its own, smaller budget", async () => {
    await expect(
      buildShell({ specifiersFile, shareBudget: 1_000 }),
    ).rejects.toThrow(/share: entry and static imports are .* over the budget/);
  }, 120_000);
});
