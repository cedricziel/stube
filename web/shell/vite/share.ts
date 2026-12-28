/**
 * The share page (design D27), built on its own into the shell's build: it carries only the
 * Svelte and UI code it uses, so a guest's phone stays within its budget. It gets the shell's
 * import map, for the module it mounts later and for the one hash in the CSP.
 */
import { fileURLToPath } from "node:url";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { budgetError } from "@stube/vite-plugin";
import { build, type InlineConfig } from "vite";
import type { ImportMap } from "./runtime.ts";

/** The share page's initial-load budget in gzip bytes (design D27). */
export const SHARE_BUDGET = 40_000;

const ROOT = fileURLToPath(new URL("..", import.meta.url));

export async function buildSharePage(
  map: ImportMap,
  runtimeStyles: readonly string[],
  outDir: string,
  budget = SHARE_BUDGET,
): Promise<void> {
  // The budget is about what ships; a test run's NODE_ENV would build Svelte for development.
  const env = process.env["NODE_ENV"];
  process.env["NODE_ENV"] = "production";
  try {
    await build(config(map, runtimeStyles, outDir, budget));
  } finally {
    // Assigning `undefined` would store that word.
    if (env === undefined) delete process.env["NODE_ENV"];
    else process.env["NODE_ENV"] = env;
  }
}

function config(
  map: ImportMap,
  runtimeStyles: readonly string[],
  outDir: string,
  budget: number,
): InlineConfig {
  return {
    root: ROOT,
    configFile: false,
    logLevel: "warn",
    // The shell's build copied them already.
    publicDir: false,
    // A module renders into a shadow root, which needs these beside its own.
    define: { STUBE_RUNTIME_STYLES: JSON.stringify(runtimeStyles) },
    plugins: [
      svelte({ configFile: false }),
      {
        name: "stube:share-page",
        transformIndexHtml: () => [
          {
            tag: "script",
            attrs: { type: "importmap" },
            children: JSON.stringify(map),
            injectTo: "head-prepend",
          },
        ],
        generateBundle(_, bundle) {
          const overBudget = budgetError("share", bundle, budget);
          if (overBudget) this.error(overBudget);
        },
      },
    ],
    build: {
      target: "es2022",
      outDir,
      emptyOutDir: false,
      rolldownOptions: { input: { share: `${ROOT}share.html` } },
    },
  };
}
