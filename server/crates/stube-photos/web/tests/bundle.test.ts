import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const dist = [
  resolve(process.cwd(), "server/crates/stube-photos/web/dist"),
  resolve(process.cwd(), "dist"),
].find((path) => existsSync(resolve(path, "stube-bundle.json")));

describe("Photos web bundle", () => {
  it("includes a hashed entry and every generated bundle file", () => {
    expect(dist).toBeDefined();
    if (!dist) return;
    const bundle = JSON.parse(
      readFileSync(resolve(dist, "stube-bundle.json"), "utf8"),
    ) as { id: string; entry: string; files: readonly string[] };

    expect(bundle.id).toBe("photos");
    expect(bundle.files).toContain(bundle.entry);
    expect(bundle.entry).toMatch(/-[A-Za-z0-9_-]{8}\.js$/);
    for (const file of bundle.files) {
      expect(existsSync(resolve(dist, file)), file).toBe(true);
      expect(file).toMatch(/-[A-Za-z0-9_-]{8}\.(?:js|css)$/);
    }
  });
});
