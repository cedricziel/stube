/** `stube-bundle.json`: the bundle metadata of design D5 plus the file list. */
import type { Rolldown } from "vite";

export interface WindowDefaults {
  readonly multi: boolean;
  readonly default_size?: readonly [number, number];
  readonly min_size?: readonly [number, number];
}

export interface BackgroundDecl {
  readonly id: string;
  readonly slot: "mini-player";
  readonly title: string;
  readonly autostart: boolean;
}

/** What a module states about its bundle in the plugin options. */
export interface BundleOptions {
  /** The module id, as in its Rust manifest. */
  readonly id: string;
  /** The web contract range the bundle needs. Default `^1`. */
  readonly contract?: string;
  readonly windows?: WindowDefaults;
  readonly backgrounds?: readonly BackgroundDecl[];
  /** Object types any window may accept (documentation for "Send to…"). */
  readonly accepts?: readonly string[];
}

/** How the bundle gets its framework runtime (design D4). */
export type Runtime =
  | { readonly mode: "shared"; readonly svelte: string }
  | { readonly mode: "bundled" };

export interface BundleMetadata {
  readonly id: string;
  readonly contract: string;
  readonly runtime: Runtime;
  /** Paths relative to the output directory. */
  readonly entry: string;
  readonly css: readonly string[];
  readonly windows: WindowDefaults;
  readonly backgrounds: readonly BackgroundDecl[];
  readonly accepts: readonly string[];
  /** Every output file except `stube-bundle.json`, sorted. */
  readonly files: readonly string[];
}

/** The extensions the server serves bundle files with (design D2). */
export const SERVED_EXTENSIONS = new Set([
  "js",
  "css",
  "svg",
  "woff2",
  "png",
  "webp",
  "json",
  "wasm",
]);

export function bundleMetadata(
  options: BundleOptions,
  runtime: Runtime,
  bundle: Rolldown.OutputBundle,
): BundleMetadata {
  const outputs = Object.values(bundle);
  const entry = outputs.find(
    (file): file is Rolldown.OutputChunk =>
      file.type === "chunk" && file.isEntry,
  );
  if (!entry)
    throw new Error("@stube/vite-plugin: the build has no entry chunk");
  const files = outputs.map((file) => file.fileName).sort();
  for (const file of files) {
    if (!SERVED_EXTENSIONS.has(file.split(".").pop() ?? ""))
      throw new Error(
        `@stube/vite-plugin: ${file}: the server serves only ${[...SERVED_EXTENSIONS].join(", ")} files; turn off sourcemaps or convert the asset`,
      );
  }
  return {
    id: options.id,
    contract: options.contract ?? "^1",
    runtime,
    entry: entry.fileName,
    css: files.filter((file) => file.endsWith(".css")),
    windows: options.windows ?? { multi: true },
    backgrounds: options.backgrounds ?? [],
    accepts: options.accepts ?? [],
    files,
  };
}
