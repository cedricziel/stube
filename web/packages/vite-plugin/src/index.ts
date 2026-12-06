/**
 * `@stube/vite-plugin` (design D18): builds `src/index.ts` of a module's web UI into
 * content-hashed ES modules, external stylesheets and `stube-bundle.json` (design D5).
 */
import { svelte } from "@sveltejs/vite-plugin-svelte";
import type { Plugin } from "vite";
import { bundleMetadata, type BundleOptions } from "./metadata.ts";

export type { BundleMetadata, BundleOptions } from "./metadata.ts";

export interface StubeOptions extends BundleOptions {
  /** The module's entry, relative to the Vite root. Default `src/index.ts`. */
  readonly entry?: string;
}

/** Bare specifiers a module bundle leaves to the page's import map. */
const isShared = (id: string): boolean =>
  id === "@stube/sdk" || id === "svelte" || id.startsWith("svelte/");

function stubeBundle(options: StubeOptions): Plugin {
  return {
    name: "stube:bundle",
    apply: "build",
    config: () => ({
      build: {
        target: "es2022",
        emptyOutDir: true,
        cssCodeSplit: true,
        lib: {
          entry: { index: options.entry ?? "src/index.ts" },
          formats: ["es"],
        },
        rolldownOptions: {
          external: isShared,
          output: {
            entryFileNames: "[name]-[hash].js",
            chunkFileNames: "[name]-[hash].js",
            assetFileNames: "[name]-[hash][extname]",
          },
        },
      },
    }),
    generateBundle(_, bundle) {
      this.emitFile({
        type: "asset",
        fileName: "stube-bundle.json",
        source: `${JSON.stringify(bundleMetadata(options, bundle), null, 2)}\n`,
      });
    },
  };
}

/** The plugins for a module UI build: Svelte with external CSS, then the bundle writer. */
export function stube(options: StubeOptions): Plugin[] {
  return [
    ...svelte({
      configFile: false,
      emitCss: true,
      compilerOptions: { css: "external" },
    }),
    stubeBundle(options),
  ];
}
