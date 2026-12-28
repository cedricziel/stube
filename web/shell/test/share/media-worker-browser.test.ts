// The share page's media worker (design D27) in a real browser, over a real connection.
import { readFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { chromium, type Browser, type BrowserContext } from "playwright";
import { afterAll, beforeAll, describe, expect, it, vi } from "vitest";

const file = (name: string): Buffer =>
  readFileSync(new URL(`../../public/${name}`, import.meta.url));

const FILE = "0190aa00-0000-7000-8000-000000000001";
/** Larger than anything a page should hold; its bytes are made as they are asked for. */
const SIZE = 150 * 1024 * 1024;
const CHUNK = Buffer.alloc(64 * 1024, 7);

interface Served {
  readonly authorization: string | undefined;
  readonly range: string | undefined;
  closedEarly: boolean;
}

const served: Served[] = [];
let server: Server;
let origin: string;
let browser: Browser;

/** The page's side of the worker: it answers for its own nonce with its own token. */
const PAGE = `<!doctype html><script>
  const nonce = [...crypto.getRandomValues(new Uint8Array(16))].map((b) => b.toString(16).padStart(2, "0")).join("");
  const token = "token-" + location.hash.slice(1);
  navigator.serviceWorker.addEventListener("message", (event) => {
    if (event.data.nonce === nonce) event.ports[0].postMessage({ token });
  });
  navigator.serviceWorker.startMessages();
  window.address = "media/" + nonce + "/${FILE}";
  window.ready = (async () => {
    await navigator.serviceWorker.register("media-worker.js");
    await navigator.serviceWorker.ready;
    if (!navigator.serviceWorker.controller?.scriptURL.endsWith("/s/media-worker.js"))
      await new Promise((done) => navigator.serviceWorker.addEventListener("controllerchange", done, { once: true }));
  })();
</script>`;

beforeAll(async () => {
  server = createServer((request, response) => {
    const path = (request.url ?? "").split("?")[0];
    const send = (type: string, body: Buffer | string): void => {
      response.writeHead(200, { "content-type": type });
      response.end(body);
    };
    if (path === "/s/") {
      send("text/html", PAGE);
      return;
    }
    if (path === "/app") {
      send("text/html", "<!doctype html>");
      return;
    }
    if (path === "/s/media-worker.js" || path === "/sw.js") {
      send("text/javascript", file(path.slice(path.lastIndexOf("/") + 1)));
      return;
    }
    if (path !== `/api/files/v1/files/${FILE}/content`) {
      response.writeHead(404).end();
      return;
    }
    const record: Served = {
      authorization: request.headers.authorization,
      range: request.headers.range,
      closedEarly: false,
    };
    served.push(record);
    const range = /^bytes=(\d+)-(\d*)$/.exec(request.headers.range ?? "");
    const start = Number(range?.[1] ?? 0);
    const end = range?.[2] ? Number(range[2]) : SIZE - 1;
    response.writeHead(range ? 206 : 200, {
      "content-type": "video/mp4",
      "content-length": end - start + 1,
      "content-security-policy": "sandbox",
      ...(range
        ? {
            "content-range": `bytes ${String(start)}-${String(end)}/${String(SIZE)}`,
          }
        : {}),
    });
    let left = end - start + 1;
    const pump = () => {
      while (left > 0) {
        const part = CHUNK.subarray(0, Math.min(left, CHUNK.length));
        left -= part.length;
        if (!response.write(part)) {
          response.once("drain", pump);
          return;
        }
      }
      response.end();
    };
    response.on("close", () => {
      record.closedEarly = !response.writableFinished;
    });
    pump();
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  origin = `http://127.0.0.1:${String((server.address() as AddressInfo).port)}`;
  browser = await chromium.launch();
});

afterAll(async () => {
  await browser.close();
  server.closeAllConnections();
  server.close();
});

async function open(context: BrowserContext, name: string) {
  const page = await context.newPage();
  await page.goto(`${origin}/s/#${name}`);
  await page.evaluate("window.ready");
  return page;
}

/** Asks for `range` of the page's recording; the status, range, policy and length. */
const ask = (range: string) => `(async () => {
  const got = await fetch(window.address, { headers: { range: "${range}" } });
  const body = await got.arrayBuffer();
  return [got.status, got.headers.get("content-range"), got.headers.get("content-security-policy"), body.byteLength];
})()`;

describe("media worker in a browser", () => {
  it(
    "reads_a_large_file_in_ranges_with_each_pages_own_token",
    { timeout: 60_000 },
    async () => {
      const context = await browser.newContext();
      const one = await open(context, "one");
      const two = await open(context, "two");
      served.length = 0;

      expect(await one.evaluate(ask("bytes=140000000-140000009"))).toEqual([
        206,
        `bytes 140000000-140000009/${String(SIZE)}`,
        "sandbox",
        10,
      ]);
      await two.evaluate(ask("bytes=0-9"));

      expect(served.map((s) => [s.authorization, s.range])).toEqual([
        ["Bearer token-one", "bytes=140000000-140000009"],
        ["Bearer token-two", "bytes=0-9"],
      ]);
      await context.close();
    },
  );

  it(
    "a_cancelled_media_request_closes_the_server_connection",
    { timeout: 60_000 },
    async () => {
      const context = await browser.newContext();
      const page = await open(context, "one");
      served.length = 0;

      await page.evaluate(`(async () => {
        const stop = new AbortController();
        const got = await fetch(window.address, { headers: { range: "bytes=0-" }, signal: stop.signal });
        await got.body.getReader().read();
        stop.abort();
      })()`);

      await vi.waitFor(
        () => {
          expect(served[0]?.closedEarly).toBe(true);
        },
        { timeout: 20_000 },
      );
      await context.close();
    },
  );

  it(
    "app_worker_and_share_worker_live_side_by_side",
    { timeout: 60_000 },
    async () => {
      const context = await browser.newContext();
      const app = await context.newPage();
      await app.goto(`${origin}/app`);
      await app.evaluate(`(async () => {
        await navigator.serviceWorker.register("/sw.js");
        await navigator.serviceWorker.ready;
      })()`);
      const share = await open(context, "one");

      const workers = await share.evaluate(`(async () =>
        (await navigator.serviceWorker.getRegistrations())
          .map((r) => new URL(r.scope).pathname + " " + new URL(r.active.scriptURL).pathname)
          .sort())()`);
      expect(workers).toEqual(["/ /sw.js", "/s/ /s/media-worker.js"]);
      expect(await share.evaluate(ask("bytes=0-9"))).toEqual([
        206,
        `bytes 0-9/${String(SIZE)}`,
        "sandbox",
        10,
      ]);
      await context.close();
    },
  );
});
