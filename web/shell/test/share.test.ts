// @vitest-environment node
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { beforeAll, describe, expect, it, vi } from "vitest";
import { en } from "../src/texts/en.ts";
import { buildSharePage } from "../vite/share.ts";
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

  it("leaves the desktop's texts out", () => {
    const entry = /src="\/(assets\/share-[^"]+\.js)"/.exec(
      shell.read("share.html"),
    )?.[1];
    expect(shell.read(entry ?? "missing")).not.toContain(
      en.notifications.dismissed,
    );
  });

  /** A part loaded later can fail on a weak signal, and cannot be asked for again. */
  it("needs no more of its own code to open a view link", () => {
    const entry = /src="\/(assets\/share-[^"]+\.js)"/.exec(
      shell.read("share.html"),
    )?.[1];
    expect(shell.read(entry ?? "missing")).not.toMatch(/import\([^)]*View-/);
  });

  it("has its own, smaller budget", async () => {
    await expect(
      buildShell({ specifiersFile, shareBudget: 1_000 }),
    ).rejects.toThrow(/share: entry and static imports are .* over the budget/);
  }, 120_000);

  it("leaves an unset NODE_ENV unset", async () => {
    vi.stubEnv("NODE_ENV", undefined);
    try {
      const out = mkdtempSync(join(tmpdir(), "stube-share-"));
      await buildSharePage({ imports: {} }, [], out);
      expect("NODE_ENV" in process.env).toBe(false);
    } finally {
      vi.unstubAllEnvs();
    }
  }, 120_000);
});
