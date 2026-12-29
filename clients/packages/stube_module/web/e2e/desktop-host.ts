import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { FILES_DIST, ROOT, SESSION, SHELL_DIST } from "./backend.ts";

const json = (path: string): any => JSON.parse(readFileSync(path, "utf8"));

/** The header `content_security_policy` in `serve.rs` sends with the desktop, read from its source. */
export function desktopPolicy(): string {
  const source = readFileSync(join(ROOT, "server/crates/stube-web/src/serve.rs"), "utf8");
  const written = /format!\(\s*"(default-src 'none'; [^"]*)"/.exec(source)![1]!.replace(/\\\n\s*/g, "");
  const map = /<script type="importmap">([^]*?)<\/script>/.exec(readFileSync(join(SHELL_DIST, "index.html"), "utf8"))![1]!;
  const values = [`'self' 'sha256-${createHash("sha256").update(map).digest("base64")}'`, "'self'"];
  return written.replaceAll("{}", () => values.shift()!);
}

/** What the desktop reads at its start, with Files as its one module. */
export function manifest(): unknown {
  const bundle = json(join(FILES_DIST, "stube-bundle.json")) as { entry: string; css: string[] };
  const at = (file: string): string => `/ui/modules/files/${file}`;
  return {
    build: "b3:test",
    contract: "1.5.0",
    runtime: { svelte: "" },
    import_map: json(join(SHELL_DIST, "importmap.json")),
    household: { id: SESSION.household_id, name: "Synthetic" },
    modules: [
      {
        id: "files",
        version: "0.1.0",
        authorized: true,
        surface: {
          nav: { name: "Files", icon: "files" },
          routes: ["/files/folder/{id}", "/files/file/{id}"],
          open_with: [{ mime: "*/*", route: "/files/file/{id}" }],
          share_targets: [],
        },
        bundle: { ...bundle, entry: at(bundle.entry), css: bundle.css.map(at) },
        content_reads: [],
      },
    ],
    system_apps: [],
    features: { notifications: false, web_push: false, semantic_search: false },
  };
}
