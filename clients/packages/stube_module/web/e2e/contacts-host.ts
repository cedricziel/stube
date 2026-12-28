import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { SHELL_DIST, type Answer } from "./backend.ts";
import { hostScript, renderHostPage } from "./render-host-page.ts";

const dist = new URL("../../../../../server/crates/stube-contacts/web/dist/", import.meta.url).pathname;
const at = (name: string): string => "/ui/modules/contacts/" + name;

export const contactsBuilt = existsSync(join(dist, "stube-bundle.json")) && existsSync(join(SHELL_DIST, "importmap.json"));

/** The page Hub renders for the real Contacts bundle. */
export function contactsHostPage(): string {
  const bundle = JSON.parse(readFileSync(join(dist, "stube-bundle.json"), "utf8")) as { entry: string; css: string[]; contract: string };
  return renderHostPage({
    bridge: hostScript(),
    importMap: (JSON.parse(readFileSync(join(SHELL_DIST, "importmap.json"), "utf8")) as { imports: Record<string, string> }).imports,
    config: {
      contractVersion: "1.5.0",
      module: { id: "contacts", version: "0.1.0" },
      bundle: { entry: at(bundle.entry), css: bundle.css.map(at), contract: bundle.contract },
      route: "/",
      linkKey: "page-key",
      theme: { scheme: "light", contrast: "normal", reducedMotion: false },
    },
  }).html;
}

/** A file of the bundle. */
export function contactsAsset(path: string): Answer | undefined {
  if (!path.startsWith(at("")) || path.includes("..")) return undefined;
  const type = path.endsWith(".js") ? "text/javascript" : "text/css";
  return { body: readFileSync(join(dist, path.slice(at("").length))), type };
}
