/**
 * The shared runtime (design D4): every shared specifier becomes an entry chunk under
 * `assets/rt/`, and the import map that resolves the bare specifiers to those chunks goes inline
 * into `index.html` and into `importmap.json` for the UI manifest. `stube-shell.json` records the
 * Svelte version the runtime was built from, which the server checks shared bundles against.
 */
import {
  budgetError,
  type SharedSpecifiers,
  writeSharedSpecifiers,
} from "@stube/vite-plugin";
import { resolve } from "node:path";
import type { Plugin, Rolldown } from "vite";
import { buildSharePage } from "./share.ts";

/**
 * The shell's initial-load budget in gzip bytes (design D18). It counts the scripts that
 * `index.html` imports, and not the desktop, which loads right after them as a part of its own:
 * about 152 KB of scripts and styles in all until the greeting shows (January 2027).
 */
export const SHELL_BUDGET = 80_000;

export interface RuntimeOptions {
  /** Where to write the shared specifiers; default `@stube/sdk/shared-specifiers.json`. */
  readonly specifiersFile?: string | undefined;
  /** Gzip budget of the initial load in bytes; default 80 KB. */
  readonly budget?: number | undefined;
  /** Gzip budget of the share page's initial load in bytes; default 40 KB. */
  readonly shareBudget?: number | undefined;
}

export interface ImportMap {
  readonly imports: Readonly<Record<string, string>>;
}

const RUNTIME_PREFIX = "rt-";

/** The entry name of a specifier's chunk: `@stube/sdk` → `rt-stube-sdk`. */
const entryName = (specifier: string): string =>
  RUNTIME_PREFIX + specifier.replace(/^@/, "").replaceAll("/", "-");

/** Rolldown inputs for every shared specifier, keyed by entry name. */
export function runtimeInputs(
  specifiers: readonly string[],
): Record<string, string> {
  return Object.fromEntries(specifiers.map((s) => [entryName(s), s]));
}

/** Where entry chunks go: runtime entries under `assets/rt/`, the rest under `assets/`. */
export const entryFileNames = (chunk: { name: string }): string =>
  chunk.name.startsWith(RUNTIME_PREFIX)
    ? `assets/rt/${chunk.name.slice(RUNTIME_PREFIX.length)}-[hash].js`
    : "assets/[name]-[hash].js";

/** The import map for the runtime entry chunks in `bundle`. */
export function importMapFrom(
  specifiers: readonly string[],
  bundle: Rolldown.OutputBundle,
): ImportMap {
  const byName = new Map(
    Object.values(bundle)
      .filter(
        (file): file is Rolldown.OutputChunk =>
          file.type === "chunk" && file.isEntry,
      )
      .map((chunk) => [chunk.name, chunk.fileName]),
  );
  const imports: Record<string, string> = {};
  for (const specifier of specifiers) {
    const file = byName.get(entryName(specifier));
    if (!file) throw new Error(`no runtime chunk for ${specifier}`);
    imports[specifier] = `/${file}`;
  }
  return { imports };
}

const isHtmlEntry = (chunk: Rolldown.OutputChunk): boolean =>
  chunk.isEntry && (chunk.facadeModuleId?.endsWith(".html") ?? false);

/** The stylesheets of the runtime chunks: the styles of the components a module renders. */
export function runtimeStyles(bundle: Rolldown.OutputBundle): string[] {
  const seen = new Set<string>();
  const styles = new Set<string>();
  const visit = (name: string): void => {
    const chunk = bundle[name];
    if (chunk?.type !== "chunk" || seen.has(name)) return;
    seen.add(name);
    for (const file of chunk.viteMetadata?.importedCss ?? [])
      styles.add(`/${file}`);
    chunk.imports.forEach(visit);
  };
  for (const file of Object.values(bundle))
    if (file.type === "chunk" && file.name.startsWith(RUNTIME_PREFIX))
      visit(file.fileName);
  return [...styles].sort();
}

/** Builds the runtime chunks, writes the import map and checks the initial-load budget. */
export function shellRuntime(
  list: SharedSpecifiers,
  options: RuntimeOptions = {},
): Plugin {
  let map: ImportMap | undefined;
  let outDir = "";
  let styles: readonly string[] = [];
  const mapFor = (bundle: Rolldown.OutputBundle): ImportMap =>
    (map ??= importMapFrom(list.specifiers, bundle));
  return {
    name: "stube:shell-runtime",
    apply: "build",
    configResolved(config) {
      outDir = resolve(config.root, config.build.outDir);
    },
    async writeBundle() {
      if (map) await buildSharePage(map, styles, outDir, options.shareBudget);
    },
    buildStart() {
      map = undefined;
      writeSharedSpecifiers(list, options.specifiersFile);
    },
    transformIndexHtml: {
      order: "post",
      handler(_, ctx) {
        if (!ctx.bundle) return [];
        return [
          {
            tag: "script",
            attrs: { type: "importmap" },
            children: JSON.stringify(mapFor(ctx.bundle)),
            injectTo: "head-prepend",
          },
        ];
      },
    },
    generateBundle: {
      order: "post",
      handler(_, bundle) {
        const overBudget = budgetError(
          "shell",
          bundle,
          options.budget ?? SHELL_BUDGET,
          isHtmlEntry,
        );
        if (overBudget) this.error(overBudget);
        styles = runtimeStyles(bundle);
        this.emitFile({
          type: "asset",
          fileName: "importmap.json",
          source: `${JSON.stringify(mapFor(bundle), null, 2)}\n`,
        });
        this.emitFile({
          type: "asset",
          fileName: "stube-shell.json",
          source: `${JSON.stringify({ svelte: list.svelte }, null, 2)}\n`,
        });
      },
    },
  };
}
