import { cpSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { FONTS_DIR, fontErrors } from "../src/fonts.ts";

describe("vendored fonts", () => {
  let copy = "";
  const fresh = (): string => {
    copy = mkdtempSync(join(tmpdir(), "stube-fonts-"));
    cpSync(FONTS_DIR, copy, { recursive: true });
    return copy;
  };
  afterEach(() => {
    if (copy) rmSync(copy, { recursive: true, force: true });
  });

  it("committed_fonts_pass", () => {
    expect(fontErrors(FONTS_DIR)).toEqual([]);
  });

  it("hash_mismatch_fails", () => {
    const dir = fresh();
    writeFileSync(
      join(dir, "atkinson-hyperlegible-mono-latin.woff2"),
      "not the font",
    );
    expect(fontErrors(dir)).toEqual([
      "atkinson-hyperlegible-mono-latin.woff2: SHA-256 differs from fonts.lock.json",
    ]);
  });

  it("missing_licence_fails", () => {
    const dir = fresh();
    rmSync(join(dir, "OFL.txt"));
    expect(fontErrors(dir)).toEqual(["OFL.txt is missing"]);
  });
});
