import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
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

  it("files_bundle_fits_the_server_limit", () => {
    const bytes = readdirSync(dist, { recursive: true, encoding: "utf8" })
      .filter((file) => file !== "stube-bundle.json")
      .map((file) => statSync(resolve(dist, file)))
      .reduce((total, entry) => total + (entry.isFile() ? entry.size : 0), 0);

    // `MAX_BUNDLE_BYTES` in `stube-web`: the server refuses to start past it.
    expect(bytes).toBeLessThanOrEqual(8 * 1024 * 1024);
  });
});
