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
const CHUNK = Buffer.alloc(64 * 1024, 128);
/** The start of a WAV file of that size: 8 kHz mono silence, which a media element can seek. */
const HEAD = Buffer.alloc(44);
HEAD.write("RIFF", 0);
HEAD.writeUInt32LE(SIZE - 8, 4);
HEAD.write("WAVEfmt ", 8);
HEAD.writeUInt32LE(16, 16);
HEAD.writeUInt16LE(1, 20);
HEAD.writeUInt16LE(1, 22);
HEAD.writeUInt32LE(8000, 24);
HEAD.writeUInt32LE(8000, 28);
HEAD.writeUInt16LE(1, 32);
HEAD.writeUInt16LE(8, 34);
HEAD.write("data", 36);
HEAD.writeUInt32LE(SIZE - 44, 40);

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
      "content-type": "audio/wav",
      "content-length": end - start + 1,
      "content-security-policy": "sandbox",
      ...(range
        ? {
            "content-range": `bytes ${String(start)}-${String(end)}/${String(SIZE)}`,
          }
        : {}),
    });
    let left = end - start + 1;
    if (start < HEAD.length) {
      const part = HEAD.subarray(start, Math.min(end + 1, HEAD.length));
      left -= part.length;
      response.write(part);
    }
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

/** Plays the page's recording in an audio element and seeks to `part` of its length. */
const play = (part: number) => `(async () => {
  const audio = document.createElement("audio");
  audio.preload = "auto";
  const next = (name) => new Promise((done, failed) => {
    audio.addEventListener(name, done, { once: true });
    audio.addEventListener("error", () => failed(new Error("did not load")), { once: true });
  });
  audio.src = window.address;
  document.body.append(audio);
  await next("loadedmetadata");
  audio.currentTime = audio.duration * ${String(part)};
  await next("seeked");
})()`;

const startOf = (range: string | undefined): number =>
  Number(/^bytes=(\d+)-/.exec(range ?? "")?.[1] ?? -1);

describe("media worker in a browser", () => {
  it(
    "reads_a_large_file_in_ranges_with_each_pages_own_token",
    { timeout: 60_000 },
    async () => {
      const context = await browser.newContext();
      const one = await open(context, "one");
      const two = await open(context, "two");
      served.length = 0;

      await one.evaluate(play(0.9));
      expect(new Set(served.map((s) => s.authorization))).toEqual(
        new Set(["Bearer token-one"]),
      );
      expect(served.some((s) => startOf(s.range) > SIZE * 0.8)).toBe(true);

      served.length = 0;
      await two.evaluate(play(0.5));
      // Page one's player is still there, and may ask for one more range after its seek. Only
      // page two asks for the start and the middle now.
      const start = served.filter((s) => startOf(s.range) === 0);
      const middle = served.filter(
        (s) => Math.abs(startOf(s.range) / SIZE - 0.5) < 0.1,
      );
      expect(start).not.toEqual([]);
      expect(middle).not.toEqual([]);
      expect(
        new Set([...start, ...middle].map((s) => s.authorization)),
      ).toEqual(new Set(["Bearer token-two"]));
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

      await page.evaluate(play(0.5));
      await page.evaluate(`(() => {
        const audio = document.querySelector("audio");
        audio.removeAttribute("src");
        audio.load();
      })()`);

      await vi.waitFor(
        () => {
          expect(served.length).toBeGreaterThan(0);
          expect(served.every((s) => s.closedEarly)).toBe(true);
        },
        { timeout: 20_000 },
      );
      await context.close();
    },
  );

  it(
    "a_tab_or_a_script_opening_the_address_gets_nothing",
    { timeout: 60_000 },
    async () => {
      const context = await browser.newContext();
      const page = await open(context, "one");
      served.length = 0;

      expect(
        await page.evaluate("fetch(window.address).then((got) => got.status)"),
      ).toBe(404);
      const tab = await context.newPage();
      const address = await page.evaluate<string>(
        "new URL(window.address, location.href).href",
      );
      expect((await tab.goto(address))?.status()).toBe(404);
      expect(served).toEqual([]);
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
      served.length = 0;
      await share.evaluate(play(0.5));
      expect(served[0]?.authorization).toBe("Bearer token-one");
      await context.close();
    },
  );
});
