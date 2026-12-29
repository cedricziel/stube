import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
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

  it("files_bundle_stays_within_the_size_the_server_accepts", () => {
    // `MAX_BUNDLE_BYTES` in stube-web: the server refuses to start above it.
    const total = readdirSync(dist, { recursive: true, encoding: "utf8" })
      .filter((path) => path !== "stube-bundle.json")
      .map((path) => statSync(resolve(dist, path)))
      .reduce((sum, file) => sum + (file.isFile() ? file.size : 0), 0);

    expect(total).toBeLessThanOrEqual(16 * 1024 * 1024);
  });
});
