/**
 * A large recording through a view link, in a real browser (design D27): the built share page,
 * its media worker and the built Files app against a stand-in server. `make web` builds both.
 */
import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { createServer, type Server, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";
import { extname } from "node:path";
import {
  chromium,
  type Browser,
  type BrowserContext,
  type Page,
} from "playwright";
import {
  afterAll,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { takesWorker } from "../../src/share/media.ts";

const SHELL = new URL("../../dist/", import.meta.url);
const FILES = new URL(
  "../../../../server/crates/stube-files/web/dist/",
  import.meta.url,
);
const TYPES: Record<string, string> = {
  ".js": "text/javascript",
  ".css": "text/css",
  ".svg": "image/svg+xml",
  ".woff2": "font/woff2",
  ".html": "text/html",
};

/** Far more than a page may hold; its bytes are made as they are asked for. */
const SIZE = 300 * 1024 * 1024;
const CHUNK = Buffer.alloc(64 * 1024, 128);
/** Small enough that the page reads it whole where it has no address to stream from. */
const SMALL = 1024 * 1024;
const sizeOf = (link: string): number => (link === "c" ? SMALL : SIZE);
/** The start of a WAV file of that size: 8 kHz mono silence, which a media element can seek. */
function head(size: number): Buffer {
  const bytes = Buffer.alloc(44);
  bytes.write("RIFF", 0);
  bytes.writeUInt32LE(size - 8, 4);
  bytes.write("WAVEfmt ", 8);
  bytes.writeUInt32LE(16, 16);
  bytes.writeUInt16LE(1, 20);
  bytes.writeUInt16LE(1, 22);
  bytes.writeUInt32LE(8000, 24);
  bytes.writeUInt32LE(8000, 28);
  bytes.writeUInt16LE(1, 32);
  bytes.writeUInt16LE(8, 34);
  bytes.write("data", 36);
  bytes.writeUInt32LE(size - 44, 40);
  return bytes;
}

/** A link's secret is one letter; its file's id ends in it. */
const fileOf = (link: string): string =>
  `0190aa00-0000-7000-8000-00000000000${link}`;

interface Read {
  readonly file: string;
  readonly authorization: string | undefined;
  readonly from: number;
}

let reads: Read[] = [];
const ended = new Set<string>();
let limited = false;
/** The network is gone: every read of a file's bytes is cut off. */
let offline = false;
/** Requests under this path are never answered. */
let silent: string | undefined;
const openReads = new Set<ServerResponse>();
let server: Server;
let origin: string;
let browser: Browser;

const json = (response: ServerResponse, body: unknown): void => {
  response.writeHead(200, { "content-type": "application/json" });
  response.end(JSON.stringify(body));
};

function send(response: ServerResponse, at: URL, headers = {}): void {
  if (!existsSync(at)) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, {
    "content-type": TYPES[extname(at.pathname)] ?? "application/octet-stream",
    ...headers,
  });
  response.end(readFileSync(at));
}

/** The policy the server sends with `/s/`. */
function policy(page: string): string {
  const map = /<script type="importmap">(.*?)<\/script>/s.exec(page)?.[1] ?? "";
  const hash = createHash("sha256").update(map).digest("base64");
  return (
    `default-src 'none'; script-src 'self' 'sha256-${hash}'; style-src 'self'; ` +
    "style-src-attr 'unsafe-inline'; img-src 'self' blob: data:; media-src 'self' blob:; " +
    "font-src 'self'; connect-src 'self'; worker-src 'self'; frame-src 'none'; object-src 'none'"
  );
}

function content(
  response: ServerResponse,
  file: string,
  authorization: string | undefined,
  range: string | undefined,
): void {
  const link = file.slice(-1);
  if (offline) {
    response.socket?.destroy();
    return;
  }
  openReads.add(response);
  response.on("close", () => openReads.delete(response));
  const size = sizeOf(link);
  const header = head(size);
  const asked = /^bytes=(\d+)-(\d*)$/.exec(range ?? "");
  const start = Number(asked?.[1] ?? 0);
  const end = asked?.[2] ? Number(asked[2]) : size - 1;
  reads.push({ file, authorization, from: start });
  if (ended.has(link) || authorization !== `Bearer token-${link}`) {
    response.writeHead(401).end();
    return;
  }
  if (limited) {
    response.writeHead(429, { "retry-after": "30" }).end();
    return;
  }
  response.writeHead(asked ? 206 : 200, {
    "content-type": "audio/wav",
    "content-length": end - start + 1,
    "accept-ranges": "bytes",
    "x-content-type-options": "nosniff",
    "content-security-policy": "sandbox",
    ...(asked
      ? {
          "content-range": `bytes ${String(start)}-${String(end)}/${String(size)}`,
        }
      : {}),
  });
  let left = end - start + 1;
  if (start < header.length) {
    const part = header.subarray(start, Math.min(end + 1, header.length));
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
  pump();
}

beforeAll(async () => {
  const sharePage = readFileSync(new URL("share.html", SHELL), "utf8");
  const bundle = JSON.parse(
    readFileSync(new URL("stube-bundle.json", FILES), "utf8"),
  ) as {
    entry: string;
    css: string[];
    contract: string;
    windows: unknown;
    accepts: string[];
  };
  const inFiles = (name: string) => `/ui/modules/files/${name}`;

  server = createServer((request, response) => {
    const { pathname } = new URL(request.url ?? "/", "http://stand.in");
    if (silent && pathname.startsWith(silent)) return;
    if (pathname === "/s/") {
      response.writeHead(200, {
        "content-type": "text/html",
        "content-security-policy": policy(sharePage),
      });
      response.end(sharePage);
      return;
    }
    if (pathname === "/app") {
      response.writeHead(200, { "content-type": "text/html" }).end();
      return;
    }
    if (pathname === "/s/media-worker.js" || pathname === "/sw.js") {
      send(response, new URL(pathname.split("/").at(-1) ?? "", SHELL));
      return;
    }
    if (pathname.startsWith("/assets/")) {
      send(response, new URL(pathname.slice(1), SHELL));
      return;
    }
    if (pathname.startsWith("/ui/modules/files/")) {
      send(
        response,
        new URL(pathname.slice("/ui/modules/files/".length), FILES),
      );
      return;
    }
    if (pathname === "/api/v1/share-links/redeem") {
      let body = "";
      request.on("data", (part: Buffer) => (body += part.toString()));
      request.on("end", () => {
        const { token: link } = JSON.parse(body) as { token: string };
        if (ended.has(link) || link === "0") response.writeHead(404).end();
        else
          json(response, {
            access_token: `token-${link}`,
            expires_in: 900,
            object: `stube:files:file:${fileOf(link)}`,
            role: "viewer",
          });
      });
      return;
    }
    if (pathname === "/ui/link-entry/files") {
      json(response, {
        build: "1",
        bundle: {
          ...bundle,
          entry: inFiles(bundle.entry),
          css: bundle.css.map(inFiles),
          runtime: "shared",
          backgrounds: [],
        },
      });
      return;
    }
    const node = /^\/api\/files\/v1\/nodes\/([0-9a-f-]+)$/.exec(pathname)?.[1];
    if (node) {
      json(response, {
        id: `stube:files:file:${node}`,
        kind: "file",
        name: "recording.mp4",
        size: sizeOf(node.slice(-1)),
        media_type: "video/mp4",
        modified_at: "2026-01-01T00:00:00Z",
        modified_by: null,
        version: 1,
        origin: "managed",
        blake3: null,
        available: true,
      });
      return;
    }
    const file = /^\/api\/files\/v1\/files\/([0-9a-f-]+)\/content$/.exec(
      pathname,
    )?.[1];
    if (file) {
      content(
        response,
        file,
        request.headers.authorization,
        request.headers.range,
      );
      return;
    }
    response.writeHead(404).end();
  });
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  origin = `http://127.0.0.1:${String((server.address() as AddressInfo).port)}`;
  browser = await chromium.launch();
});

beforeEach(() => {
  reads = [];
  ended.clear();
  limited = false;
  offline = false;
  silent = undefined;
});

afterAll(async () => {
  await browser.close();
  server.closeAllConnections();
  server.close();
});

/** The share page opened with `link`. */
async function open(context: BrowserContext, link: string): Promise<Page> {
  const page = await context.newPage();
  await page.goto(`${origin}/s/#${link}`);
  return page;
}

/** As `open`, with the recording loaded in its player. */
async function watch(context: BrowserContext, link: string): Promise<Page> {
  const page = await open(context, link);
  // Not `waitForFunction`: the page's policy forbids what it evaluates.
  await vi.waitFor(
    async () => {
      expect(await page.evaluate(PLAYER_READY)).toBe(true);
    },
    { timeout: 30_000 },
  );
  return page;
}

/** The player lies in the app's shadow root. */
const PLAYER = `(function find(root) {
  for (const element of root.querySelectorAll("*")) {
    if (element.tagName === "VIDEO") return element;
    const inside = element.shadowRoot && find(element.shadowRoot);
    if (inside) return inside;
  }
  return null;
})(document)`;
const PLAYER_READY = `(${PLAYER})?.readyState >= 1`;

/** Seeks to `part` of the recording and waits until it is there. */
const seek = (page: Page, part: number) =>
  page.evaluate(`new Promise((done, failed) => {
    const video = ${PLAYER};
    const target = video.duration * ${String(part)};
    // Not the player's own start-up seek, whose event may still be on its way.
    video.addEventListener("seeked", function there() {
      if (video.seeking || Math.abs(video.currentTime - target) > 1) return;
      video.removeEventListener("seeked", there);
      done();
    });
    video.addEventListener("error", () => failed(new Error("did not load")), { once: true });
    video.currentTime = target;
  })`);

/** Seeks far, and requires bytes from there to have been read with the link's own token. */
async function seeksFrom(page: Page, link: string, part: number) {
  reads = reads.filter((read) => read.file !== fileOf(link));
  await seek(page, part);
  const mine = reads.filter((read) => read.file === fileOf(link));
  expect(mine.some((read) => read.from > SIZE * (part - 0.05))).toBe(true);
  expect(new Set(mine.map((read) => read.authorization))).toEqual(
    new Set([`Bearer token-${link}`]),
  );
}

const source = (page: Page) =>
  page.evaluate<string>(`(${PLAYER}).getAttribute("src")`);

const registrations = (page: Page) =>
  page.evaluate<
    string[]
  >(`navigator.serviceWorker.getRegistrations().then((all) =>
    all.map((one) => new URL(one.scope).pathname).sort())`);

/** Stops the workers, as a browser does with an idle one. */
async function stopWorkers(page: Page) {
  const session = await page.context().newCDPSession(page);
  await session.send("ServiceWorker.enable");
  await session.send("ServiceWorker.stopAllWorkers");
  await session.detach();
}

const run = (check: (context: BrowserContext) => Promise<void>) => async () => {
  const context = await browser.newContext();
  try {
    await check(context);
  } finally {
    await context.close();
  }
};

describe("a large recording through a view link", { timeout: 90_000 }, () => {
  it(
    "plays_in_ranges_and_twenty_seeks_stay_under_the_rate_limit",
    run(async (context) => {
      const page = await watch(context, "a");
      expect(await source(page)).toMatch(
        new RegExp(`/s/media/[0-9a-f]{32}/${fileOf("a")}#t=0\\.001$`),
      );
      for (let n = 0; n < 20; n += 1)
        await seek(page, ((n * 7) % 19) / 20 + 0.02);
      await seeksFrom(page, "a", 0.97);
      // The gateway lets one link make 2400 requests at once.
      expect(reads.length).toBeLessThan(200);
    }),
  );

  it(
    "two_links_do_not_cross",
    run(async (context) => {
      const one = await watch(context, "a");
      const two = await watch(context, "b");
      await seeksFrom(one, "a", 0.6);
      await seeksFrom(two, "b", 0.8);
      expect(await source(one)).not.toBe(await source(two));
      expect(
        reads.every(
          (r) => r.authorization === `Bearer token-${r.file.slice(-1)}`,
        ),
      ).toBe(true);
    }),
  );

  it(
    "unregisters_on_leave_and_leaves_another_tab_playing",
    run(async (context) => {
      const one = await watch(context, "a");
      const two = await watch(context, "b");
      await one.goto(`${origin}/app`);
      await vi.waitFor(async () => {
        expect(await registrations(one)).toEqual([]);
      });
      await seeksFrom(two, "b", 0.5);
      await stopWorkers(two);
      await seeksFrom(two, "b", 0.9);
    }),
  );

  it(
    "removes_a_leftover_without_stopping_a_tab_that_plays",
    run(async (context) => {
      const playing = await watch(context, "a");
      // A closed link's page: it removes what it finds and registers nothing.
      // The worker controls it, so it goes when this page does.
      const closed = await open(context, "0");
      await closed.getByText("This link does not work").first().waitFor();
      await closed.goto(`${origin}/app`);
      await vi.waitFor(async () => {
        expect(await registrations(closed)).toEqual([]);
      });
      await seeksFrom(playing, "a", 0.5);
      await stopWorkers(playing);
      await seeksFrom(playing, "a", 0.7);

      // And one that plays: it takes the worker up again.
      const third = await watch(context, "b");
      await seeksFrom(third, "b", 0.6);
      await seeksFrom(playing, "a", 0.9);
    }),
  );

  it(
    "app_worker_and_share_worker_live_side_by_side",
    run(async (context) => {
      const app = await context.newPage();
      await app.goto(`${origin}/app`);
      await app.evaluate(`navigator.serviceWorker.register("/sw.js")
        .then(() => navigator.serviceWorker.ready).then(() => true)`);
      const page = await watch(context, "a");
      await seeksFrom(page, "a", 0.5);
      expect(await registrations(page)).toEqual(["/", "/s/"]);
    }),
  );

  it(
    "ended_link_shows_its_message",
    run(async (context) => {
      const page = await watch(context, "a");
      ended.add("a");
      await page.evaluate(
        `(${PLAYER}).currentTime = (${PLAYER}).duration * 0.5`,
      );
      await page.getByText("This link does not work").first().waitFor();
    }),
  );

  it(
    "a_rate_limited_link_says_so",
    run(async (context) => {
      const page = await watch(context, "a");
      limited = true;
      await page.evaluate(
        `(${PLAYER}).currentTime = (${PLAYER}).duration * 0.5`,
      );
      await page.getByText("Too many requests just now.").first().waitFor();
    }),
  );

  it("falls_back_without_a_worker", async () => {
    const context = await browser.newContext({ serviceWorkers: "block" });
    const page = await open(context, "a");
    await page.getByRole("button", { name: "Download to watch" }).waitFor();
    expect(await page.locator("video").count()).toBe(0);
    expect(reads).toEqual([]);
    await context.close();
  });

  it.each(["register", "getRegistration"])(
    "opens_and_plays_from_memory_when_%s_never_settles",
    async (call) => {
      const context = await browser.newContext();
      await context.addInitScript(
        `navigator.serviceWorker.${call} = () => new Promise(() => {});`,
      );
      const page = await watch(context, "c");
      expect(await source(page)).toMatch(/^blob:/);
      await context.close();
    },
  );

  it.each([false, true])(
    "switching_links_in_one_tab_keeps_working_playing_%s",
    async (playing) => {
      const context = await browser.newContext();
      await context.addInitScript(`
        const real = ServiceWorkerRegistration.prototype.unregister;
        ServiceWorkerRegistration.prototype.unregister = function () {
          window.unregisters = (window.unregisters ?? 0) + 1;
          return real.call(this);
        };`);
      const page = await watch(context, "a");
      for (let n = 1; n <= 10; n += 1) {
        const link = n % 2 ? "b" : "a";
        await page.evaluate(`location.hash = "${link}"`);
        await vi.waitFor(
          async () => {
            expect(await page.evaluate(PLAYER_READY)).toBe(true);
            expect(await source(page)).toContain(`${fileOf(link)}#`);
          },
          { timeout: 20_000 },
        );
        if (playing) await seeksFrom(page, link, 0.3 + n / 20);
      }
      expect(await page.evaluate("window.unregisters ?? 0")).toBe(0);
      expect(await registrations(page)).toEqual(["/s/"]);
      await context.close();
    },
  );

  it.each([
    ["/api/v1/share-links/redeem", "Could not open the link"],
    ["/ui/link-entry/", "Check your connection, then try again."],
    ["/ui/modules/files/index-", "This did not load"],
  ])(
    "opening_ends_with_a_message_when_%s_never_answers",
    async (path, words) => {
      silent = path;
      const context = await browser.newContext();
      const page = await open(context, "a");
      await page.getByText(words).first().waitFor({ timeout: 45_000 });
      await context.close();
    },
  );

  it(
    "a_network_lost_while_playing_ends_in_the_apps_message_with_the_download",
    run(async (context) => {
      const page = await watch(context, "a");
      offline = true;
      for (const response of openReads) response.socket?.destroy();
      await page.evaluate(
        `(${PLAYER}).currentTime = (${PLAYER}).duration * 0.5`,
      );
      // The browser keeps trying for a while before the element gives up.
      const lost = Date.now();
      await page
        .getByText("This preview could not be loaded.")
        .waitFor({ timeout: 75_000 });
      console.log("MESSAGE_AFTER_MS", Date.now() - lost);
      await page.getByRole("button", { name: "Download" }).waitFor();
    }),
  );

  it("gives_firefox_no_worker", () => {
    expect(
      takesWorker("Mozilla/5.0 (X11; rv:140.0) Gecko/20100101 Firefox/140.0"),
    ).toBe(false);
    expect(
      takesWorker(
        "Mozilla/5.0 (iPhone) AppleWebKit/605.1.15 FxiOS/140.0 Mobile Safari/605.1.15",
      ),
    ).toBe(true);
    expect(
      takesWorker(
        "Mozilla/5.0 (Macintosh) AppleWebKit/605.1.15 Version/26.0 Safari/605.1.15",
      ),
    ).toBe(true);
  });
});
