/**
 * Regenerates `@stube/sdk/shared-specifiers.json` from the workspace's Svelte `exports` map
 * (design D4). The shell build does the same; run this with
 * `pnpm --filter @stube/vite-plugin run shared-specifiers` without building the shell.
 */
import {
  generateSharedSpecifiers,
  writeSharedSpecifiers,
} from "../src/shared.ts";

writeSharedSpecifiers(generateSharedSpecifiers());
