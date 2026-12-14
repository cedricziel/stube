/**
 * The Web App Manifest (design D2): emitted as `manifest.webmanifest` at the root of the shell
 * build, with the start URL and scope at `/`, the colours from the design tokens and the Stube
 * mark as a content-hashed icon.
 */
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { tokens } from "@stube/tokens";
import type { Plugin } from "vite";

const MARK = fileURLToPath(
  new URL("../../../docs/design/stube-mark.svg", import.meta.url),
);
const LEGACY_PWA_MARK_SHA256 =
  "f9b047260d46cf6a0278ad61b658a4b681ca1f1ff50654656834245282b1cd56";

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
export function webAppManifestPlugin(markPath = MARK): Plugin {
  return {
    name: "stube:web-app-manifest",
    apply: "build",
    generateBundle() {
      let mark: Buffer;
      try {
        mark = readFileSync(markPath);
      } catch {
        this.error(`Legacy PWA mark is missing or unreadable: ${markPath}`);
      }
      const digest = createHash("sha256").update(mark).digest("hex");
      if (digest !== LEGACY_PWA_MARK_SHA256) {
        this.error(
          `Legacy PWA mark digest mismatch: expected ${LEGACY_PWA_MARK_SHA256}`,
        );
      }
      const ref = this.emitFile({
        type: "asset",
        name: "stube-mark.svg",
        source: mark,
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
