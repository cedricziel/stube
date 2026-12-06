/**
 * Vendored fonts (design D19): woff2 files with their licence and a lock of SHA-256 hashes in
 * `web/packages/tokens/fonts/`, checked by `make tokens-check` and declared by `fonts.css`.
 */
import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { GENERATED } from "./css.ts";
import { ROOT } from "./model.ts";

export const FONTS_DIR = join(ROOT, "web/packages/tokens/fonts");

export interface VendoredFont {
  readonly family: string;
  readonly subset: string;
  readonly file: string;
  /** Where the file came from (Google Fonts). */
  readonly source: string;
  readonly weight: string;
  readonly unicodeRange: string;
  readonly sha256: string;
}

export interface FontLock {
  readonly fonts: readonly VendoredFont[];
}

export const loadFontLock = (dir = FONTS_DIR): FontLock =>
  JSON.parse(readFileSync(join(dir, "fonts.lock.json"), "utf8")) as FontLock;

/** One message per missing licence or file, and per file whose hash differs from the lock. */
export function fontErrors(dir: string): string[] {
  const errors: string[] = [];
  if (!existsSync(join(dir, "OFL.txt"))) {
    errors.push("OFL.txt is missing");
  } else if (
    !readFileSync(join(dir, "OFL.txt"), "utf8").includes(
      "SIL Open Font License",
    )
  ) {
    errors.push("OFL.txt is not the SIL Open Font License");
  }
  for (const font of loadFontLock(dir).fonts) {
    const file = join(dir, font.file);
    if (!existsSync(file)) {
      errors.push(`${font.file} is missing`);
      continue;
    }
    const hash = createHash("sha256").update(readFileSync(file)).digest("hex");
    if (hash !== font.sha256) {
      errors.push(`${font.file}: SHA-256 differs from fonts.lock.json`);
    }
  }
  return errors;
}

/** `fonts.css`: one `@font-face` per vendored subset, relative to `dist/`. */
export function renderFontsCss(lock: FontLock): string {
  const faces = lock.fonts.map(
    (font) => `/* ${font.family}, ${font.subset} */
@font-face {
  font-family: ${JSON.stringify(font.family)};
  font-style: normal;
  font-weight: ${font.weight};
  font-display: swap;
  src: url(${JSON.stringify(`../fonts/${font.file}`)}) format("woff2");
  unicode-range: ${font.unicodeRange};
}
`,
  );
  return [`/* ${GENERATED} */\n`, ...faces].join("\n");
}
