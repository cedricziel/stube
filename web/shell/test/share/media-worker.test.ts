// The share page's media worker (design D27), run against a stand-in for its global scope.
import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { describe, expect, it, vi } from "vitest";

const SOURCE = readFileSync(
  new URL("../../public/media-worker.js", import.meta.url),
  "utf8",
);
const ORIGIN = "https://stube.example";
const NONCE = "0123456789abcdef0123456789abcdef";
const FILE = "0190aa00-0000-7000-8000-000000000001";
const ADDRESS = `${ORIGIN}/s/media/${NONCE}/${FILE}`;

interface Asked {
  readonly nonce: string;
  readonly file: string;
}

/** A page: answers with a token for its own nonce, and keeps what the worker tells it. */
function page(nonce: string, token: () => string | null) {
  const told: unknown[] = [];
  const asked: Asked[] = [];
  return {
    told,
    asked,
    postMessage(message: Asked, [port]: MessagePort[]) {
      asked.push(message);
      if (message.nonce !== nonce || !port) return;
      port.onmessage = (event) => told.push(event.data);
      port.postMessage({ token: token() });
    },
  };
}

function worker(
  pages: ReturnType<typeof page>[],
  answer = () =>
    new Response("bytes", {
      status: 206,
      headers: {
        "content-range": "bytes 0-4/10",
        "content-security-policy": "sandbox",
        "x-content-type-options": "nosniff",
      },
    }),
) {
  const listeners = new Map<string, (event: unknown) => void>();
  const fetch = vi.fn<(url: string, init: RequestInit) => Promise<Response>>(
    () => Promise.resolve(answer()),
  );
  const self = {
    location: new URL(`${ORIGIN}/s/media-worker.js`),
    addEventListener: (type: string, listener: (event: unknown) => void) =>
      listeners.set(type, listener),
    skipWaiting: vi.fn(),
    clients: {
      claim: vi.fn(),
      matchAll: () => Promise.resolve(pages),
    },
  };
  runInNewContext(SOURCE, {
    self,
    fetch,
    URL,
    Response,
    MessageChannel,
    setTimeout,
    clearTimeout,
    Promise,
  });
  /** What the worker answers `request` with; `undefined` where it leaves it alone. */
  async function request(
    url: string,
    init: { method?: string; range?: string; destination?: string } = {},
  ) {
    let answered: Promise<Response> | undefined;
    const signal = new AbortController().signal;
    listeners.get("fetch")?.({
      request: {
        url,
        method: init.method ?? "GET",
        destination: init.destination ?? "video",
        headers: new Headers(init.range ? { range: init.range } : {}),
        signal,
      },
      respondWith: (response: Promise<Response>) => {
        answered = response;
      },
    });
    return { response: answered && (await answered), signal };
  }
  return { request, fetch, listeners, claim: self.clients.claim };
}

describe("media worker", () => {
  it("answers_only_the_media_address", async () => {
    const { request, fetch } = worker([page(NONCE, () => "tok")]);
    for (const url of [
      `${ORIGIN}/s/`,
      `${ORIGIN}/s/app.js`,
      `${ORIGIN}/api/files/v1/files/${FILE}/content`,
      `${ORIGIN}/app/media/${NONCE}/${FILE}`,
      `${ORIGIN}/s/media/${NONCE}/${FILE}/more`,
      `${ORIGIN}/s/media/${NONCE}/..%2f..%2fadmin`,
      `${ORIGIN}/s/media/short/${FILE}`,
      `${ADDRESS}?x=1`,
      `https://elsewhere.example/s/media/${NONCE}/${FILE}`,
    ])
      expect((await request(url)).response, url).toBeUndefined();
    expect(
      (await request(ADDRESS, { method: "POST" })).response,
    ).toBeUndefined();
    expect(fetch).not.toHaveBeenCalled();
  });

  /** Not a tab, a frame or a script: nothing shows the file as a page of this origin. */
  it("answers_only_a_media_element", async () => {
    const { request, fetch } = worker([page(NONCE, () => "tok")]);
    for (const destination of [
      "",
      "document",
      "iframe",
      "embed",
      "object",
      "script",
      "image",
    ])
      expect(
        (await request(ADDRESS, { destination })).response,
        destination,
      ).toBeUndefined();
    expect(fetch).not.toHaveBeenCalled();
    expect(
      (await request(ADDRESS, { destination: "audio" })).response?.status,
    ).toBe(206);
  });

  it("asks_the_content_route_with_the_pages_token_and_range", async () => {
    const { request, fetch } = worker([page(NONCE, () => "tok")]);
    const { signal } = await request(ADDRESS, { range: "bytes=0-" });
    expect(fetch).toHaveBeenCalledWith(
      `/api/files/v1/files/${FILE}/content?disposition=inline`,
      {
        headers: { authorization: "Bearer tok", range: "bytes=0-" },
        cache: "no-store",
        credentials: "omit",
        redirect: "error",
        signal,
      },
    );
  });

  it("keeps_status_range_and_safety_headers_in_a_new_response", async () => {
    let sent: Response | undefined;
    const { request } = worker([page(NONCE, () => "tok")], () => {
      sent = new Response("bytes", {
        status: 206,
        headers: {
          "content-range": "bytes 0-4/10",
          "content-security-policy": "sandbox",
        },
      });
      return sent;
    });
    const { response } = await request(ADDRESS);
    expect(response).not.toBe(sent);
    expect(response?.status).toBe(206);
    expect(response?.headers.get("content-range")).toBe("bytes 0-4/10");
    expect(response?.headers.get("content-security-policy")).toBe("sandbox");
    expect(await response?.text()).toBe("bytes");
  });

  it("holds_no_token_between_requests", async () => {
    let token = "first";
    const owner = page(NONCE, () => token);
    const { request, fetch } = worker([owner]);
    await request(ADDRESS);
    token = "renewed";
    await request(ADDRESS);
    expect(owner.asked).toHaveLength(2);
    expect(fetch.mock.calls[1]?.[1].headers).toEqual({
      authorization: "Bearer renewed",
    });
    expect(SOURCE).not.toMatch(/caches|indexedDB|localStorage/);
  });

  it("takes_over_a_page_that_asks_and_nothing_else", async () => {
    const { listeners, claim } = worker([]);
    const waited: Promise<unknown>[] = [];
    const told = (data: unknown) =>
      listeners.get("message")?.({
        data,
        waitUntil: (done: Promise<unknown>) => waited.push(done),
      });
    told({ token: "x" });
    expect(claim).not.toHaveBeenCalled();
    told("stube-claim");
    await Promise.all(waited);
    expect(claim).toHaveBeenCalledOnce();
  });

  it("without_a_page_that_owns_the_address_it_requests_nothing", async () => {
    for (const pages of [[], [page("f".repeat(32), () => "other")]]) {
      vi.useFakeTimers();
      const { request, fetch } = worker(pages);
      const answered = request(ADDRESS);
      await vi.advanceTimersByTimeAsync(60_000);
      expect((await answered).response?.status).toBe(503);
      expect(fetch).not.toHaveBeenCalled();
      vi.useRealTimers();
    }
  });

  it("a_page_without_a_token_is_answered_at_once_and_nothing_is_asked", async () => {
    const { request, fetch } = worker([page(NONCE, () => null)]);
    expect((await request(ADDRESS)).response?.status).toBe(503);
    expect(fetch).not.toHaveBeenCalled();
  });

  it("one_pages_token_never_serves_another", async () => {
    const other = "f".repeat(32);
    const { request, fetch } = worker([
      page(NONCE, () => "mine"),
      page(other, () => "theirs"),
    ]);
    await request(`${ORIGIN}/s/media/${other}/${FILE}`);
    await request(ADDRESS);
    expect(fetch.mock.calls.map((call) => call[1].headers)).toEqual([
      { authorization: "Bearer theirs" },
      { authorization: "Bearer mine" },
    ]);
  });

  it("tells_the_page_when_the_route_refuses", async () => {
    const owner = page(NONCE, () => "tok");
    const { request } = worker(
      [owner],
      () => new Response(null, { status: 401 }),
    );
    expect((await request(ADDRESS)).response?.status).toBe(401);
    await vi.waitFor(() => {
      expect(owner.told).toEqual([{ refused: 401 }]);
    });
  });
});
