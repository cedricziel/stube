// The share page's media worker (design D27), served from `/s/media-worker.js`, so its scope is
// `/s/`. A media element cannot send a link's token; this adds it to the element's own range
// requests. It answers one address, to a media element only, holds nothing between requests
// and stores nothing: every request asks the page that owns the address for the token.

// `media/<the page's nonce>/<file id>` under the scope.
const ADDRESS =
  /^\/s\/media\/([0-9a-f]{32})\/([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})$/;
// A page may have to redeem its link again before it can answer.
const ANSWER_WITHIN = 10_000;

// The parts of a service worker's global scope used here; the DOM library lacks them.
/** @typedef {{ postMessage(message: unknown, transfer: Transferable[]): void }} Page */
/** @typedef {{ request: Request, respondWith(response: Promise<Response>): void }} Fetch */
/** @typedef {{ waitUntil(done: Promise<unknown>): void }} Activation */
/** @typedef {Activation & { data: unknown }} Claim */
/** @typedef {{ token: string, line: MessagePort }} Owner */
const worker = /** @type {{
  location: { origin: string },
  skipWaiting(): Promise<void>,
  clients: { claim(): Promise<void>, matchAll(options: { type: "window" }): Promise<Page[]> },
  addEventListener(type: "install", listener: () => void): void,
  addEventListener(type: "activate", listener: (event: Activation) => void): void,
  addEventListener(type: "fetch", listener: (event: Fetch) => void): void,
  addEventListener(type: "message", listener: (event: Claim) => void): void,
}} */ (/** @type {unknown} */ (self));

worker.addEventListener("install", () => void worker.skipWaiting());
worker.addEventListener("activate", (event) => {
  event.waitUntil(worker.clients.claim());
});

// A page that opens while this worker already runs asks to be taken over.
worker.addEventListener("message", (event) => {
  if (event.data === "stube-claim") event.waitUntil(worker.clients.claim());
});

worker.addEventListener("fetch", (event) => {
  const { request } = event;
  if (request.method !== "GET") return;
  // Only a media element: a tab or a frame would show the stored file as a page of this origin.
  if (request.destination !== "video" && request.destination !== "audio")
    return;
  const url = new URL(request.url);
  if (url.origin !== worker.location.origin || url.search) return;
  const [, nonce, file] = ADDRESS.exec(url.pathname) ?? [];
  if (nonce && file) event.respondWith(answer(request, nonce, file));
});

/**
 * The token of the page that owns `nonce`, and the line back to it; `null` with no such page or
 * no token.
 * @param {string} nonce
 * @param {string} file
 * @returns {Promise<Owner | null>}
 */
async function ownerOf(nonce, file) {
  const pages = await worker.clients.matchAll({ type: "window" });
  if (pages.length === 0) return null;
  return new Promise((resolve) => {
    const timer = setTimeout(resolve, ANSWER_WITHIN, null);
    for (const page of pages) {
      const { port1, port2 } = new MessageChannel();
      port1.onmessage = (
        /** @type {MessageEvent<{ token: string | null }>} */ event,
      ) => {
        clearTimeout(timer);
        const { token } = event.data;
        resolve(token ? { token, line: port1 } : null);
      };
      // Only the page whose nonce this is answers.
      page.postMessage({ type: "stube-media", nonce, file }, [port2]);
    }
  });
}

/**
 * @param {Request} request
 * @param {string} nonce
 * @param {string} file
 */
async function answer(request, nonce, file) {
  const owner = await ownerOf(nonce, file);
  // Never a request without the token.
  if (!owner) return new Response(null, { status: 503 });
  /** @type {Record<string, string>} */
  const headers = { authorization: `Bearer ${owner.token}` };
  const range = request.headers.get("range");
  if (range) headers["range"] = range;
  const got = await fetch(
    `/api/files/v1/files/${file}/content?disposition=inline`,
    {
      headers,
      cache: "no-store",
      credentials: "omit",
      redirect: "error",
      // A request the element gives up also ends the server's.
      signal: request.signal,
    },
  );
  // The page says what became of the link; the element only sees a failed load.
  if (!got.ok) owner.line.postMessage({ refused: got.status });
  owner.line.close();
  // A new response has no address of its own: later ranges are asked for here again, not of
  // the content route, which the element cannot authorize.
  return new Response(got.body, {
    status: got.status,
    statusText: got.statusText,
    headers: got.headers,
  });
}
