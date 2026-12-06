import { describe, expect, it } from "vitest";
import { buildFixture } from "./build.ts";

describe("gzip budget", () => {
  it("fails_over_budget_with_sizes", async () => {
    await expect(
      buildFixture("shared-module", { id: "files", budget: 200 }),
    ).rejects.toThrow(
      /files: entry and static imports are [\d.]+ KB gzip \(index-[\w-]+\.js [\d.]+ KB\), over the budget of 0\.2 KB/,
    );
  });

  it("passes_within_the_default_budget", async () => {
    const built = await buildFixture("shared-module", { id: "files" });
    expect(built.files).toContain("stube-bundle.json");
  });
});
