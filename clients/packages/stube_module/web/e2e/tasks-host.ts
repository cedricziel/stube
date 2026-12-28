import { readFileSync } from "node:fs";
import { join } from "node:path";
import { SHELL_DIST, type Answer } from "./backend.ts";
import { hostScript, renderHostPage } from "./render-host-page.ts";

const dist = new URL("../../../../../server/crates/stube-tasks/web/dist/", import.meta.url).pathname;
const at = (name: string): string => "/ui/modules/tasks/" + name;
const json = (path: string): any => JSON.parse(readFileSync(path, "utf8"));

/** The page Hub renders for the real Tasks bundle. */
export function tasksHostPage(): string {
  const bundle = json(join(dist, "stube-bundle.json")) as { entry: string; css: string[]; contract: string };
  return renderHostPage({
    bridge: hostScript(),
    importMap: (json(join(SHELL_DIST, "importmap.json")) as { imports: Record<string, string> }).imports,
    config: {
      contractVersion: "1.4.0",
      module: { id: "tasks", version: "0.1.0" },
      bundle: { entry: at(bundle.entry), css: bundle.css.map(at), contract: bundle.contract },
      route: "/",
      theme: { scheme: "light", contrast: "normal", reducedMotion: false },
    },
  }).html;
}

/** A file of the bundle. */
export function tasksAsset(path: string): Answer | undefined {
  if (!path.startsWith(at("")) || path.includes("..")) return undefined;
  return { body: readFileSync(join(dist, path.slice(at("").length))), type: path.endsWith(".js") ? "text/javascript" : "text/css" };
}
