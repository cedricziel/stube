/**
 * The Web App Manifest (design D2): emitted as `manifest.webmanifest` at the root of the shell
 * build, with the start URL and scope at `/`, the colours from the design tokens and the Stube
 * mark as a content-hashed icon.
 */
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { tokens } from "@stube/tokens";
import type { Plugin } from "vite";

const MARK = fileURLToPath(
  new URL("../../../docs/design/stube-mark.svg", import.meta.url),
);

export interface WebAppManifest {
  readonly name: string;
  readonly short_name: string;
  readonly start_url: string;
  readonly scope: string;
  readonly display: "standalone";
  readonly background_color: string;
  readonly theme_color: string;
  readonly icons: readonly {
    readonly src: string;
    readonly sizes: string;
    readonly type: string;
    readonly purpose: string;
  }[];
}

/** The manifest with the icon at `icon` (a root-relative URL). */
export function webAppManifest(icon: string): WebAppManifest {
  return {
    name: "Stube",
    short_name: "Stube",
    start_url: "/",
    scope: "/",
    display: "standalone",
    background_color: tokens.light.desktop,
    theme_color: tokens.light.accent,
    icons: [{ src: icon, sizes: "any", type: "image/svg+xml", purpose: "any" }],
  };
}

/** Emits `manifest.webmanifest` and the icon it names. */
export function webAppManifestPlugin(): Plugin {
  return {
    name: "stube:web-app-manifest",
    apply: "build",
    generateBundle() {
      const ref = this.emitFile({
        type: "asset",
        name: "stube-mark.svg",
        source: readFileSync(MARK),
      });
      const manifest = webAppManifest(`/${this.getFileName(ref)}`);
      this.emitFile({
        type: "asset",
        fileName: "manifest.webmanifest",
        source: `${JSON.stringify(manifest, null, 2)}\n`,
      });
    },
  };
}
