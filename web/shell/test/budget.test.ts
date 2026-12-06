import { gzipSync } from "node:zlib";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { buildShell } from "./build.ts";

/** Gzip bytes of `file` and every module it imports statically, transitively. */
function initialLoad(
  dir: string,
  file: string,
  seen = new Set<string>(),
): number {
  if (seen.has(file)) return 0;
  seen.add(file);
  const code = readFileSync(join(dir, file), "utf8");
  let total = gzipSync(code).length;
  for (const [, spec] of code.matchAll(
    /(?:^|[;\s])import\s*(?:[^'"]*?from\s*)?["']\.\/([^"']+)["']/g,
  ))
    total += initialLoad(dir, join(file, "..", spec ?? ""), seen);
  return total;
}

describe("initial load", () => {
  it("initial_load_within_80kb", async () => {
    const shell = await buildShell();
    const entry = /<script type="module"[^>]* src="\/([^"]+)"/.exec(
      shell.read("index.html"),
    )?.[1];
    expect(entry).toBeDefined();
    const bytes = initialLoad(shell.dir, entry ?? "");
    expect(bytes).toBeGreaterThan(0);
    expect(bytes).toBeLessThanOrEqual(80_000);
  }, 120_000);

  it("fails_the_build_over_budget", async () => {
    await expect(buildShell({ budget: 1_000 })).rejects.toThrow(
      /shell: entry and static imports are .* over the budget of 1\.0 KB/,
    );
  }, 120_000);
});
