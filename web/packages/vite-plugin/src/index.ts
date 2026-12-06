/**
 * `@stube/vite-plugin` (design D18): builds `src/index.ts` of a module's web UI into
 * content-hashed ES modules, external stylesheets and `stube-bundle.json` (design D5).
 */
import { dirname, isAbsolute, join, resolve, sep } from "node:path";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { VERSION as COMPILER_VERSION } from "svelte/compiler";
import type { Plugin } from "vite";
import { budgetError, DEFAULT_BUDGET } from "./budget.ts";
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
export { budgetError } from "./budget.ts";
export {
  generateSharedSpecifiers,
  type SharedSpecifiers,
  writeSharedSpecifiers,
} from "./shared.ts";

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
  /** Gzip budget in bytes for the entry and its static imports; default 60 KB. */
  readonly budget?: number;
  /** Where the dev server proxies `/api`, `/bff` and `/ui`; default `STUBE_DEV_SERVER`. */
  readonly devServer?: string;
  /** The shell's sources, which modules may not import; relative to the Vite root. */
  readonly shellDir?: string;
}

const insideDir = (path: string, dir: string): boolean =>
  path.startsWith(dir.endsWith(sep) ? dir : dir + sep);

/** Why the bundle may not import `id`, or undefined when it may. */
function forbidden(
  id: string,
  importer: string | undefined,
  shared: ReadonlySet<string> | null,
  shellDir: string,
): string | undefined {
  if (id === "@stube/shell" || id.startsWith("@stube/shell/"))
    return `imports shell source ${id}`;
  if (id.startsWith("/assets/") || id.startsWith("/ui/"))
    return `${id}: modules may not import a server URL; import @stube/sdk or bundle the code`;
  if (importer && (id.startsWith(".") || isAbsolute(id))) {
    const path = resolve(dirname(importer), id);
    if (insideDir(path, shellDir)) return `imports shell source ${path}`;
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
  let shellDir = join(ROOT, "web", "shell");
  return {
    name: "stube:bundle",
    apply: "build",
    // Before Vite's resolver, which would report a forbidden import as merely unresolved.
    enforce: "pre",
    config: () => ({
      // The shell serves a module under `/ui/modules/<id>/`: emitted assets such as workers
      // resolve against the importing chunk, not the origin's root.
      base: "./",
      build: {
        target: "es2022",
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
      if (options.shellDir) shellDir = resolve(config.root, options.shellDir);
      if (!list) return;
      // The compiler decides which runtime APIs the output calls; the module's own Svelte (when
      // it resolves one) must agree, since its types and tooling follow it.
      const versions = new Set([
        COMPILER_VERSION,
        svelteVersionFrom(config.root) ?? COMPILER_VERSION,
      ]);
      const drift = [...versions].filter((version) => version !== list.svelte);
      if (drift.length > 0)
        throw new Error(
          `@stube/vite-plugin: this module builds with Svelte ${drift.join(" and ")}, but the shared runtime needs the shell's Svelte ${list.svelte}; rebuild against the workspace catalog or set runtime: "bundled"`,
        );
      runtime = { mode: "shared", svelte: COMPILER_VERSION };
    },
    async resolveId(id, importer) {
      const reason = forbidden(id, importer, shared, shellDir);
      if (reason) this.error(`@stube/vite-plugin: ${reason}`);
      if (id.startsWith(".") || isAbsolute(id) || shared?.has(id)) return null;
      // A bare specifier may still land in the shell through `imports`, aliases or a package.
      const resolved = await this.resolve(id, importer, { skipSelf: true });
      if (resolved && insideDir(resolved.id, shellDir))
        this.error(`@stube/vite-plugin: imports shell source ${resolved.id}`);
      return resolved;
    },
    generateBundle: {
      // After Vite's own hooks, which still drop CSS-only chunks and rewrite imports.
      order: "post",
      handler(_, bundle) {
        const overBudget = budgetError(
          options.id,
          bundle,
          options.budget ?? DEFAULT_BUDGET,
        );
        if (overBudget) this.error(`@stube/vite-plugin: ${overBudget}`);
        this.emitFile({
          type: "asset",
          fileName: "stube-bundle.json",
          source: `${JSON.stringify(bundleMetadata(options, runtime, bundle), null, 2)}\n`,
        });
      },
    },
  };
}

/** In `vite dev`, sends the server's paths (`/api`, `/bff`, `/ui`) to a running Stube server. */
export function stubeDev(devServer?: string): Plugin {
  return {
    name: "stube:dev",
    apply: "serve",
    config: () => {
      const target = devServer ?? process.env["STUBE_DEV_SERVER"];
      if (!target) return {};
      // A regex key: plain keys match by prefix, which would catch `/uikit/…` or `/api-docs.json`.
      return {
        server: {
          proxy: {
            "^/(api|bff|ui)(/|$)": { target, changeOrigin: false, ws: true },
          },
        },
      };
    },
  };
}

/** The plugins for a module UI build: Svelte with external CSS, then the bundle writer. */
export function stube(options: StubeOptions): Plugin[] {
  return [
    ...svelte({
      emitCss: true,
      compilerOptions: { css: "external" },
    }),
    stubeBundle(options),
    stubeDev(options.devServer),
  ];
}
