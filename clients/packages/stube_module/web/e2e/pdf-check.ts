import { startBackend } from "./backend.ts";
import { desktopPolicy, manifest } from "./desktop-host.ts";
import { filesHostPage } from "./files-host.ts";
import { HOME, household } from "./pdf-household.ts";

/**
 * A page to check PDFs by hand in another browser: the built Files bundle under the policies the
 * desktop and Hub send, with synthetic files and no server, account or database. After `make web`:
 *
 *   node clients/packages/stube_module/web/e2e/pdf-check.ts [port]
 */
const api = household();
/** What the app answers here: the session is right, and it has no services of its own. */
const BRIDGE = `const missing = ["events.subscribe", "objects.open", "objects.resolve", "progress", "dnd.offer"];
window.StubeBridge = {
  postMessage(raw) {
    const { id, method } = JSON.parse(raw);
    setTimeout(() => window.__stubeBridgeReply(id, missing.includes(method)
      ? { error: { code: "unavailable", message: "no" } }
      : { result: method === "session.verify" ? { verified: true } : null }));
  },
};`;
const backend = await startBackend({
  hostPage: filesHostPage().replace('<script type="importmap">', '<script src="/bridge.js"></script>$&'),
  desktopPolicy: desktopPolicy(),
  api: (request) => {
    if (request.path === "/api/v1/ui/manifest") return { body: manifest() };
    if (request.path === "/bridge.js") return { type: "text/javascript", body: BRIDGE };
    return api(request);
  },
  port: Number(process.argv[2] ?? 4173),
});
console.log(`Select a PDF and press Space. Ctrl+C stops the page.

  Desktop  ${backend.origin}/app/files/folder/${HOME.id}
  Hub      ${backend.origin}/__host
`);
