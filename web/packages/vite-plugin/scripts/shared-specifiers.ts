/**
 * Regenerates `@stube/sdk/shared-specifiers.json` from the workspace's Svelte `exports` map
 * (design D4). Run with `pnpm --filter @stube/vite-plugin run shared-specifiers`.
 */
import { writeFileSync } from "node:fs";
import {
  SPECIFIERS_FILE,
  sveltePackage,
  type SharedSpecifiers,
} from "../src/shared.ts";

/** Svelte subpaths that are not client runtime. */
const NOT_SHARED = new Set([
  "./package.json",
  "./compiler",
  "./server",
  "./internal/server",
]);

/** The list for the workspace's Svelte: every subpath with a runtime entry, plus the SDKs. */
export function generateSharedSpecifiers(): SharedSpecifiers {
  const svelte = sveltePackage(import.meta.url);
  const subpaths = Object.entries(svelte.exports)
    .filter(
      ([path, target]) =>
        !NOT_SHARED.has(path) &&
        (typeof target === "string" ||
          "default" in target ||
          "browser" in target),
    )
    .map(([path]) => (path === "." ? "svelte" : `svelte/${path.slice(2)}`));
  return {
    svelte: svelte.version,
    specifiers: ["@stube/sdk", "@stube/ui", ...subpaths].sort(),
  };
}

if (import.meta.main) {
  writeFileSync(
    SPECIFIERS_FILE,
    `${JSON.stringify(generateSharedSpecifiers(), null, 2)}\n`,
  );
}
