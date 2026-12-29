import { existsSync } from "node:fs";
import { join } from "node:path";
import { beforeAll, describe, expect, it } from "vitest";
import { buildShell, type BuiltShell } from "./build.ts";

let shell: BuiltShell;

beforeAll(async () => {
  shell = await buildShell();
}, 120_000);

describe("shell brand assets", () => {
  it("entry_document_has_favicon_touch_and_png_fallback", () => {
    const html = shell.read("index.html");
    const links = [...html.matchAll(/<link\b[^>]*>/g)].map(([link]) => link);

    expect(links).toContain(
      '<link rel="icon" href="/favicon.svg" type="image/svg+xml" />',
    );
    expect(links).toContain(
      '<link rel="icon" href="/favicon.png" type="image/png" sizes="64x64" />',
    );
    expect(links).toContain(
      '<link rel="apple-touch-icon" href="/apple-touch-icon.png" sizes="180x180" />',
    );

    for (const asset of [
      "favicon.svg",
      "favicon.png",
      "apple-touch-icon.png",
      "stube-mark.svg",
    ]) {
      expect(existsSync(join(shell.dir, asset)), `${asset} is emitted`).toBe(
        true,
      );
    }
  });
});
