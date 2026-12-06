import { cpSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { FONTS_DIR, fontErrors, loadFontLock } from "../src/fonts.ts";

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

  it("missing_lock_is_reported", () => {
    const dir = fresh();
    rmSync(join(dir, "fonts.lock.json"));
    expect(fontErrors(dir)).toEqual(["fonts.lock.json is missing or invalid"]);
  });

  it("unlisted_font_file_fails", () => {
    const dir = fresh();
    writeFileSync(join(dir, "extra.woff2"), "x");
    expect(fontErrors(dir)).toEqual([
      "extra.woff2 has no entry in fonts.lock.json",
    ]);
  });

  it("lock_fields_are_validated", () => {
    const dir = fresh();
    const lock = loadFontLock(dir);
    const [first, ...rest] = lock.fonts;
    if (!first) throw new Error("empty lock");
    const bad = {
      fonts: [
        { ...first, file: "../dist/x.woff2", unicodeRange: "U+0000; } body {" },
        ...rest,
      ],
    };
    writeFileSync(join(dir, "fonts.lock.json"), JSON.stringify(bad));
    const errors = fontErrors(dir);
    expect(errors).toContain(
      'fonts.lock.json: "../dist/x.woff2" is not a bare .woff2 file name',
    );
    expect(errors).toContain(
      'fonts.lock.json: "U+0000; } body {" is not a unicode-range',
    );
  });
});
