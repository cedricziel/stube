import { readFileSync } from "node:fs";
import { join } from "node:path";
import { ROOT, SHELL_DIST, type Answer } from "./backend.ts";
import { hostScript, renderHostPage } from "./render-host-page.ts";

export const WORKFLOWS_DIST = join(
  ROOT,
  "server/crates/stube-workflows/web/dist",
);
export const WORKFLOWS_MANIFEST = join(WORKFLOWS_DIST, "stube-bundle.json");

export interface WorkflowsBundle {
  readonly entry: string;
  readonly css: readonly string[];
  readonly contract: string;
  readonly files: readonly string[];
}

export function workflowsBundle(): WorkflowsBundle {
  return JSON.parse(readFileSync(WORKFLOWS_MANIFEST, "utf8")) as WorkflowsBundle;
}

/** The page Hub renders for Workflows' real bundle. */
export function workflowsHost(
  options: {
    readonly scheme?: "light" | "dark";
    readonly route?: string;
    readonly textScale?: number;
  } = {},
): string {
  const bundle = workflowsBundle();
  const at = (name: string) => "/ui/modules/workflows/" + name;
  const importMap = (
    JSON.parse(readFileSync(join(SHELL_DIST, "importmap.json"), "utf8")) as {
      imports: Record<string, string>;
    }
  ).imports;
  return renderHostPage({
    bridge: hostScript(),
    importMap,
    config: {
      contractVersion: "1.5.0",
      module: { id: "workflows", version: "0.1.0" },
      bundle: {
        entry: at(bundle.entry),
        css: bundle.css.map(at),
        contract: bundle.contract,
      },
      route: options.route ?? "/",
      theme: {
        scheme: options.scheme ?? "light",
        contrast: "normal",
        reducedMotion: true,
        ...(options.textScale === undefined
          ? {}
          : { textScale: options.textScale }),
      },
    },
  }).html;
}

/** A file of the built Workflows bundle, for the host page's backend. */
export function workflowsAsset(path: string): Answer | undefined {
  if (!path.startsWith("/ui/modules/workflows/")) return undefined;
  const file = path.slice("/ui/modules/workflows/".length);
  if (!workflowsBundle().files.includes(file)) return undefined;
  return {
    body: readFileSync(join(WORKFLOWS_DIST, file)),
    type: file.endsWith(".js") ? "text/javascript" : "text/css",
  };
}
