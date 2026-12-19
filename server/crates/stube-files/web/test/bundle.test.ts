import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const dist = resolve(import.meta.dirname, "../dist");

describe("Files web bundle", () => {
  it("files_bundle_declares_the_contract_that_reads_claims", () => {
    expect(existsSync(resolve(dist, "stube-bundle.json"))).toBe(true);
    const bundle = JSON.parse(
      readFileSync(resolve(dist, "stube-bundle.json"), "utf8"),
    ) as { id: string; contract: string };

    expect(bundle.id).toBe("files");
    // `/save` reads `Intent.uploads`, which web contract 1.3.0 added.
    expect(bundle.contract).toBe("^1.3");
  });
});
