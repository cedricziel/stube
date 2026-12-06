/**
 * System apps (design D21): built into the shell as lazy chunks and opened like modules, through
 * a manifest entry the shell makes up and an entry URL the loader resolves to the chunk.
 */
import { CONTRACT_VERSION } from "@stube/sdk";
import type { IconName } from "@stube/tokens/icons";
import type { Manifest, ManifestModule } from "./boot/types.ts";

type SystemApp = Manifest["system_apps"][number];

const CHUNKS: Partial<Record<SystemApp, () => Promise<unknown>>> = {
  settings: () => import("@stube/system/settings"),
};

const SCHEME = "system:";

const chunkOf = (entry: string) =>
  entry.startsWith(SCHEME)
    ? CHUNKS[entry.slice(SCHEME.length).split("?")[0] as SystemApp]
    : undefined;

/** The module entry of a system app; null while the app has no chunk. */
export function systemModule(app: {
  /** `system:<app>`. */
  readonly id: string;
  readonly name: string;
  readonly icon: IconName;
}): ManifestModule | null {
  if (!chunkOf(app.id)) return null;
  return {
    id: app.id,
    version: CONTRACT_VERSION,
    authorized: true,
    surface: {
      nav: { name: app.name, icon: app.icon },
      routes: [],
      open_with: [],
      share_targets: [],
    },
    bundle: {
      entry: app.id,
      css: [],
      contract: `^${CONTRACT_VERSION}`,
      runtime: "bundled",
      windows: { multi: false, default_size: [880, 600] },
      backgrounds: [],
      accepts: [],
    },
    content_reads: [],
  };
}

/** The loader's `importModule`: system entries load their chunk, other URLs `import()` it. */
export function importModule(url: string): Promise<unknown> {
  return chunkOf(url)?.() ?? import(/* @vite-ignore */ url);
}
