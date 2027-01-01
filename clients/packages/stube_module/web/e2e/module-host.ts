import { readFileSync } from "node:fs";
import { extname, join } from "node:path";
import { SHELL_DIST, type Answer } from "./backend.ts";
import { hostScript, renderHostPage } from "./render-host-page.ts";

const TYPES: Record<string, string> = { ".js": "text/javascript", ".css": "text/css", ".svg": "image/svg+xml" };
const json = (path: string): any => JSON.parse(readFileSync(path, "utf8"));

/** The page Hub renders for a module's real bundle, and the bundle's own files. */
export function moduleHost(id: "tasks" | "photos" | "music" | "workflows"): { page: string; asset: (path: string) => Answer | undefined } {
  const dist = new URL(`../../../../../server/crates/stube-${id}/web/dist/`, import.meta.url).pathname;
  const base = `/ui/modules/${id}/`;
  const bundle = json(join(dist, "stube-bundle.json")) as { entry: string; css: string[]; contract: string };
  const page = renderHostPage({
    bridge: hostScript(),
    importMap: (json(join(SHELL_DIST, "importmap.json")) as { imports: Record<string, string> }).imports,
    config: {
      contractVersion: "1.5.0",
      module: { id, version: "0.1.0" },
      bundle: { entry: base + bundle.entry, css: bundle.css.map((file) => base + file), contract: bundle.contract },
      route: "/",
      theme: { scheme: "light", contrast: "normal", reducedMotion: false },
    },
  }).html;
  const asset = (path: string): Answer | undefined =>
    path.startsWith(base) && !path.includes("..")
      ? { body: readFileSync(join(dist, path.slice(base.length))), type: TYPES[extname(path)] ?? "application/octet-stream" }
      : undefined;
  return { page, asset };
}
