/**
 * `@stube/vite-plugin` (design D18): builds `src/index.ts` of a module's web UI into
 * content-hashed ES modules, external stylesheets and `stube-bundle.json` (design D5).
 */
import { dirname, isAbsolute, resolve } from "node:path";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import type { Plugin } from "vite";
import {
  bundleMetadata,
  type BundleOptions,
  type Runtime,
} from "./metadata.ts";
import {
  ROOT,
  sharedSpecifiers,
  svelteVersionFrom,
  type SharedSpecifiers,
} from "./shared.ts";

export type { BundleMetadata, BundleOptions, Runtime } from "./metadata.ts";
export type { SharedSpecifiers } from "./shared.ts";

export interface StubeOptions extends BundleOptions {
  /** The module's entry, relative to the Vite root. Default `src/index.ts`. */
  readonly entry?: string;
  /**
   * `shared` (default) leaves Svelte, `@stube/sdk` and `@stube/ui` to the shell's import map;
   * `bundled` carries its own framework runtime and shares only `@stube/sdk`.
   */
  readonly runtime?: "shared" | "bundled";
  /** The shell's shared specifiers; default `@stube/sdk/shared-specifiers.json`. */
  readonly shared?: SharedSpecifiers;
}

const SHELL_DIR = `${ROOT}web/shell/`;

/** Why the bundle may not import `id`, or undefined when it may. */
function forbidden(
  id: string,
  importer: string | undefined,
  shared: ReadonlySet<string> | null,
): string | undefined {
  if (id === "@stube/shell" || id.startsWith("@stube/shell/"))
    return `imports shell source ${id}`;
  if (id.startsWith("/assets/") || id.startsWith("/ui/"))
    return `${id}: modules may not import a server URL; import @stube/sdk or bundle the code`;
  if (importer && (id.startsWith(".") || isAbsolute(id))) {
    const path = resolve(dirname(importer), id);
    if (path.startsWith(SHELL_DIR)) return `imports shell source ${path}`;
  }
  if (
    shared &&
    (id === "svelte" || id.startsWith("svelte/")) &&
    !shared.has(id)
  )
    return `${id} is not in the shell's import map; use a mapped svelte subpath or runtime: "bundled"`;
  return undefined;
}

function stubeBundle(options: StubeOptions): Plugin {
  const mode = options.runtime ?? "shared";
  const list =
    mode === "shared" ? (options.shared ?? sharedSpecifiers()) : null;
  const shared = list ? new Set(list.specifiers) : null;
  let runtime: Runtime = { mode: "bundled" };
  return {
    name: "stube:bundle",
    apply: "build",
    // Before Vite's resolver, which would report a forbidden import as merely unresolved.
    enforce: "pre",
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
          external: (id: string) =>
            shared ? shared.has(id) : id === "@stube/sdk",
          output: {
            entryFileNames: "[name]-[hash].js",
            chunkFileNames: "[name]-[hash].js",
            assetFileNames: "[name]-[hash][extname]",
          },
        },
      },
    }),
    configResolved(config) {
      if (!list) return;
      // A root outside any package (a test fixture) compiles with the plugin's own Svelte.
      const svelteVersion =
        svelteVersionFrom(config.root) ??
        svelteVersionFrom(import.meta.dirname);
      if (svelteVersion !== list.svelte)
        throw new Error(
          `@stube/vite-plugin: this module resolves Svelte ${String(svelteVersion)}, but the shared runtime needs the shell's Svelte ${list.svelte}; rebuild against the workspace catalog or set runtime: "bundled"`,
        );
      runtime = { mode: "shared", svelte: list.svelte };
    },
    resolveId(id, importer) {
      const reason = forbidden(id, importer, shared);
      if (reason) this.error(`@stube/vite-plugin: ${reason}`);
      return null;
    },
    generateBundle(_, bundle) {
      this.emitFile({
        type: "asset",
        fileName: "stube-bundle.json",
        source: `${JSON.stringify(bundleMetadata(options, runtime, bundle), null, 2)}\n`,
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
