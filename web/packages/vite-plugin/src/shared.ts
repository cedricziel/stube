/**
 * The shared runtime (design D4): the bare specifiers the shell's import map serves, generated
 * from Svelte's `exports` map into `@stube/sdk/shared-specifiers.json`.
 */
import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

/** The repository root, with a trailing slash. */
export const ROOT = fileURLToPath(new URL("../../../../", import.meta.url));

export const SPECIFIERS_FILE = createRequire(import.meta.url).resolve(
  "@stube/sdk/shared-specifiers.json",
);

export interface SharedSpecifiers {
  /** The Svelte version the shell runs; shared bundles must be built against it. */
  readonly svelte: string;
  /** Every bare specifier the import map resolves, sorted. */
  readonly specifiers: readonly string[];
}

export interface SveltePackage {
  version: string;
  exports: Record<string, string | Record<string, string>>;
}

export const sveltePackage = (from: string): SveltePackage =>
  JSON.parse(
    readFileSync(createRequire(from).resolve("svelte/package.json"), "utf8"),
  ) as SveltePackage;

/** The Svelte version resolved from `dir`, or null when `dir` cannot resolve Svelte. */
export function svelteVersionFrom(dir: string): string | null {
  try {
    return sveltePackage(join(dir, "package.json")).version;
  } catch {
    return null;
  }
}

export const sharedSpecifiers = (file = SPECIFIERS_FILE): SharedSpecifiers =>
  JSON.parse(readFileSync(file, "utf8")) as SharedSpecifiers;
