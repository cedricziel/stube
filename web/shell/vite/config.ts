/** The shell's Vite configuration (design D2, D4); `vite.config.ts` uses the defaults. */
import { fileURLToPath } from "node:url";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { generateSharedSpecifiers, stubeDev } from "@stube/vite-plugin";
import type { InlineConfig } from "vite";
import {
  entryFileNames,
  runtimeInputs,
  shellRuntime,
  type RuntimeOptions,
} from "./runtime.ts";
import { webAppManifestPlugin } from "./pwa.ts";

export type ShellBuildOptions = RuntimeOptions;

const ROOT = fileURLToPath(new URL("..", import.meta.url));

export function shellConfig(options: ShellBuildOptions = {}): InlineConfig {
  const list = generateSharedSpecifiers(import.meta.url);
  return {
    root: ROOT,
    plugins: [
      svelte({ configFile: false }),
      shellRuntime(list, options),
      webAppManifestPlugin(),
      stubeDev(),
    ],
    build: {
      target: "es2022",
      rolldownOptions: {
        input: {
          index: `${ROOT}index.html`,
          ...runtimeInputs(list.specifiers),
        },
        // Modules import the runtime chunks by name, so their exports must survive.
        preserveEntrySignatures: "strict",
        output: {
          entryFileNames,
          chunkFileNames: "assets/[name]-[hash].js",
          assetFileNames: "assets/[name]-[hash][extname]",
        },
      },
    },
  };
}
