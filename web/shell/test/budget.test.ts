import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { buildShell } from "./build.ts";

const specifiersFile = join(
  mkdtempSync(join(tmpdir(), "stube-specifiers-")),
  "shared-specifiers.json",
);

// The build itself measures the HTML entry and its static imports (design D18).
describe("initial load", () => {
  it("initial_load_within_80kb", async () => {
    await expect(buildShell({ specifiersFile })).resolves.toBeDefined();
  }, 120_000);

  it("fails_the_build_over_budget", async () => {
    await expect(buildShell({ specifiersFile, budget: 1_000 })).rejects.toThrow(
      /shell: entry and static imports are .* over the budget of 1\.0 KB/,
    );
  }, 120_000);
});
