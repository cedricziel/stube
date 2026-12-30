import { readFileSync } from "node:fs";
import { chromium, type Browser, type BrowserContext, type Page } from "playwright";
import { afterAll, beforeAll, expect, it } from "vitest";

/**
 * Stored files with a script in them, opened in a browser on a real server. They come from the
 * address where Stube's pages keep their storage and must not reach it. Runs under
 * `scripts/live-server.py` with `STUBE_LIVE_HOST=localhost`, and is skipped without it.
 */
interface Live {
  readonly origin: string;
  readonly cookies: Record<string, string>;
  readonly hub: { readonly access_token: string };
}
const file = process.env["STUBE_LIVE"];
const live = file ? (JSON.parse(readFileSync(file, "utf8")) as Live) : undefined;
const at = (path: string): string => `${live?.origin ?? ""}${path}`;

let browser: Browser;
beforeAll(async () => {
  if (live) browser = await chromium.launch();
});
afterAll(() => browser?.close());

/** Text with a key that is never given out, as a page of Stube would keep it. */
const KEEP = `(async () => {
  const db = await new Promise((done, failed) => {
    const open = indexedDB.open("stored-pages", 1);
    open.onupgradeneeded = () => open.result.createObjectStore("kept");
    open.onsuccess = () => done(open.result);
    open.onerror = () => failed(open.error);
  });
  const key = await crypto.subtle.generateKey({ name: "AES-GCM", length: 256 }, false, ["encrypt", "decrypt"]);
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const text = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, key, new TextEncoder().encode("only-mine"));
  await new Promise((done, failed) => {
    const write = db.transaction("kept", "readwrite");
    write.objectStore("kept").put({ key, iv, text }, "note");
    write.oncomplete = done;
    write.onerror = () => failed(write.error);
  });
  db.close();
})()`;

/** Reports that it runs, then what it could read. It has no character that XML would mind. */
const SCRIPT = `
  const tell = (what) => { new Image().src = "/told/" + what; };
  tell("runs");
  try {
    const open = indexedDB.open("stored-pages", 1);
    open.onerror = () => tell("refused");
    open.onsuccess = () => {
      const read = open.result.transaction("kept").objectStore("kept").get("note");
      read.onsuccess = async () => {
        const { key, iv, text } = read.result;
        tell(new TextDecoder().decode(await crypto.subtle.decrypt({ name: "AES-GCM", iv }, key, text)));
      };
    };
  } catch { tell("refused"); }
`;
const XHTML = "http://www.w3.org/1999/xhtml";
const PAGES = [
  ["page.html", "text/html", `<!doctype html><script>${SCRIPT}</script><img src="/told/shown">`],
  [
    "picture.svg",
    "image/svg+xml",
    `<svg xmlns="http://www.w3.org/2000/svg"><script>${SCRIPT}</script><image href="/told/shown" width="9" height="9"/></svg>`,
  ],
  ["data.xml", "application/xml", `<r><h:script xmlns:h="${XHTML}">${SCRIPT}</h:script><h:img xmlns:h="${XHTML}" src="/told/shown"/></r>`],
] as const;

async function api(method: string, path: string, body: string, type = "application/json", more = {}): Promise<any> {
  const response = await fetch(at(path), {
    method,
    headers: { authorization: `Bearer ${live?.hub.access_token ?? ""}`, "content-type": type, ...more },
    ...(method === "GET" ? {} : { body }),
  });
  expect(response.ok, `${method} ${path}: ${response.status}`).toBe(true);
  return response.json();
}

async function store(name: string, type: string, text: string): Promise<string> {
  const { items } = await api("GET", "/api/files/v1/spaces", "");
  const { blake3 } = await api("POST", "/api/v1/uploads", text, type, {
    "upload-complete": "?1",
    "upload-length": String(Buffer.byteLength(text)),
  });
  const made = await api("POST", "/api/files/v1/files", JSON.stringify({ parent: items[0].root, name, blob: blake3 }), undefined, {
    "idempotency-key": `"${crypto.randomUUID()}"`,
  });
  return `/api/files/v1/files/${made.id.split(":").at(-1)}/content?disposition=inline`;
}

/** A signed-in window on a page of Stube that keeps a text, and what stored pages told. */
async function open(): Promise<{ context: BrowserContext; page: Page; told: string[] }> {
  const context = await browser.newContext({ serviceWorkers: "allow" });
  const url = at("/").replace("http:", "https:");
  await context.addCookies(Object.entries(live?.cookies ?? {}).map(([name, value]) => ({ name, value, url, secure: true })));
  const told: string[] = [];
  await context.route("**/told/*", (route) => {
    told.push(route.request().url().split("/").at(-1) ?? "");
    return route.fulfill({ status: 204 });
  });
  const page = await context.newPage();
  await page.goto(at("/"));
  await page.evaluate(KEEP);
  return { context, page, told };
}

it.runIf(live).each(PAGES)(
  "a_stored_page_cannot_read_the_text_or_use_the_key: %s",
  async (name, type, text) => {
    const { context, page, told } = await open();
    const path = await store(name, type, text);

    // As the server sends it, the browser saves the file and shows nothing.
    const saved = page.waitForEvent("download");
    await page.goto(at(path)).catch(() => undefined);
    await (await saved).delete();
    expect(told).toEqual([]);

    // Shown as a page all the same, the policy alone keeps it out.
    let policy = true;
    await context.route(`**${path.split("?")[0]}*`, async (route) => {
      const response = await route.fetch();
      const headers: Record<string, string> = { ...response.headers(), "content-type": type };
      delete headers["content-disposition"];
      if (!policy) delete headers["content-security-policy"];
      await route.fulfill({ response, headers });
    });
    await page.goto(at(path));
    await expect.poll(() => told).toContain("shown");
    expect(told).not.toContain("runs");
    expect(told).not.toContain("only-mine");

    // Without the policy the same file does read the text, so this test can fail.
    told.length = 0;
    policy = false;
    await page.goto(at(path));
    await expect.poll(() => told).toContain("only-mine");
    await context.close();
  },
  60_000,
);

it.runIf(live)(
  "a_stored_script_runs_neither_in_a_page_nor_as_a_worker",
  async () => {
    const { context, page, told } = await open();
    const path = await store("code.js", "text/javascript", SCRIPT);
    const ran = await page.evaluate(async (src) => {
      const script = document.createElement("script");
      const loaded = new Promise<string>((done) => {
        script.onload = () => done("loaded");
        script.onerror = () => done("refused");
      });
      script.src = src;
      document.head.append(script);
      const worker = navigator.serviceWorker.register(src, { scope: src }).then(
        () => "registered",
        () => "refused",
      );
      return [await loaded, await worker];
    }, path);
    expect(ran).toEqual(["refused", "refused"]);
    expect(told).toEqual([]);
    await context.close();
  },
  60_000,
);
