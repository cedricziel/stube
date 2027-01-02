import { assetLabel, type TimelineAsset } from "../src/timeline.ts";
import { afterEach } from "vitest";
import { createTestContext } from "@stube/sdk/testing";
import type { TestContext } from "@stube/sdk/testing";
import { mount } from "../src/index.ts";
import { render } from "@testing-library/svelte";
import Root from "../src/Root.svelte";
import { PHOTOS_TEXTS, type PhotosTexts } from "../src/texts/index.ts";

export const asset = (n: number) =>
  `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
export const album = (n: number, extra: Record<string, unknown> = {}) => ({
  id: `stube:photos:album:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  title: `Album ${String(n)}`,
  description: "",
  count: n,
  cover: asset(n),
  role: "owner",
  shared: false,
  updated_at: "2026-07-12T10:00:00Z",
  ...extra,
});

/** What `GET /albums/{id}` answers for the album `n`. */
export const detailOf = (n: number, extra: Record<string, unknown> = {}) => ({
  id: album(n).id,
  title: `Album ${String(n)}`,
  description: "",
  cover: asset(n),
  sort: "taken_desc",
  revision: 1,
  role: "owner",
  updated_at: "2026-07-12T10:00:00Z",
  ...extra,
});

/** What the screens call a photo taken at `taken`. */
export const photoLabel = (taken: string, kind = "photo"): string =>
  assetLabel({ kind, taken_local: taken } as TimelineAsset);

/** A photo as the album's photo list and the timeline carry it. */
export const photo = (n: number, extra: Record<string, unknown> = {}) => ({
  id: asset(n),
  taken_local: "2026-07-12 10:00:00.0",
  w: 320,
  h: 240,
  kind: "photo",
  favourite: false,
  archived: false,
  has_motion: false,
  thumbhash: null,
  thumb_v: "1",
  ...extra,
});

export const json = (body: unknown, init: ResponseInit = {}) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json" },
    ...init,
  });
export const problem = (
  title: string,
  status: number,
  type = "urn:stube:problem:internal",
) =>
  new Response(JSON.stringify({ type, title, status }), {
    status,
    headers: { "content-type": "application/problem+json" },
  });

const mounted: (() => void)[] = [];
afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

export interface Options {
  /** Mounts as the shell's app windows do: in a shadow root with a copy of the page's stylesheets. */
  readonly appWindow?: boolean;
  /** Mounts the window with these texts: no window provides them by itself yet. */
  readonly texts?: PhotosTexts;
  /** The host has a save dialog of its own, as the Hub app's web view does. */
  readonly hub?: boolean;
  readonly session?: {
    kind: "user" | "link";
    role: string;
    readonly accountId?: string;
    locale?: string;
  };
  readonly albums?: (url: URL, count: number) => Response | Promise<Response>;
  /** Answers the sidebar's reads of the lists, which are empty otherwise. */
  readonly sidebar?: ((url: URL) => Response | Promise<Response>) | undefined;
  /** Answers any other request first; `undefined` leaves it to the defaults. */
  readonly other?:
    | ((
        url: URL,
        init?: RequestInit,
      ) => Response | Promise<Response> | undefined)
    | undefined;
  /** Answers `GET /albums/{id}/assets`; `count` is the number of such reads so far, this one included. */
  readonly assets?:
    ((url: URL, count: number) => Response | Promise<Response>) | undefined;
  /** Answers `GET /albums/{id}`; `count` is the number of such reads so far, this one included. */
  readonly detail?:
    ((url: URL, count: number) => Response | Promise<Response>) | undefined;
  /** Answers a timeline request before the default one does; `undefined` leaves it to the default. */
  readonly timeline?:
    ((url: URL) => Response | Promise<Response> | undefined) | undefined;
  /** Answers `POST /albums`; `count` is the number of creates so far, this one included. */
  readonly create?:
    | ((sent: SentCreate, count: number) => Response | Promise<Response>)
    | undefined;
}

/** What a create request carried. */
export interface SentCreate {
  /** The `Idempotency-Key` header as sent, quotes and all. */
  readonly key: string | null;
  readonly body: unknown;
}

export function open(path: string, options: Options = {}) {
  const element = document.createElement("div");
  if (options.appWindow) {
    const host = document.createElement("div");
    host.style.height = "100vh";
    document.body.append(host);
    host
      .attachShadow({ mode: "open" })
      .append(
        ...[...document.querySelectorAll("style")].map((style) =>
          style.cloneNode(true),
        ),
        element,
      );
  } else document.body.append(element);
  const ctx: TestContext = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: path,
    ...(options.hub ? { save: () => Promise.resolve({ saved: false }) } : {}),
    ...(options.session || options.texts
      ? {
          session: {
            ...options.session,
            ...(options.texts ? { locale: options.texts.locale ?? "en" } : {}),
          },
        }
      : {}),
  });
  const requests: string[] = [];
  let albumCalls = 0;
  const creates: SentCreate[] = [];
  const listed: string[] = [];
  const details: string[] = [];
  const photoReads: string[] = [];
  ctx.api.fetch = (target, init) => {
    const url = new URL(target, "http://stube.test");
    requests.push(`${url.pathname}${url.search}`);
    // The server takes the bare UUID in these paths, not the global id.
    if (/\/(albums|assets)\/[^/]*(:|%3A)/i.test(url.pathname))
      return Promise.resolve(
        problem("Not found", 404, "urn:stube:problem:not-found"),
      );
    const other = options.other?.(url, init);
    if (other) return Promise.resolve(other);
    const answered = url.pathname.startsWith("/api/photos/v1/timeline/")
      ? options.timeline?.(url)
      : undefined;
    if (answered) return Promise.resolve(answered);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json(
          { buckets: [{ key: "2026-07", count: 1, etag: '"b"' }] },
          { headers: { "content-type": "application/json", etag: '"l"' } },
        ),
      );
    if (url.pathname === "/api/photos/v1/timeline/buckets/2026-07")
      return Promise.resolve(
        json(
          {
            items: [
              {
                id: asset(1),
                taken_local: "2026-07-12T10:00:00",
                w: 1200,
                h: 800,
                kind: "photo",
                favourite: false,
                thumbhash: null,
                thumb_v: "v1",
              },
            ],
          },
          { headers: { "content-type": "application/json", etag: '"c"' } },
        ),
      );
    if (url.pathname === "/api/photos/v1/albums" && init?.method === "POST") {
      const sent: SentCreate = {
        key: new Headers(init.headers).get("idempotency-key"),
        body: JSON.parse(typeof init.body === "string" ? init.body : "null"),
      };
      creates.push(sent);
      return Promise.resolve(
        options.create?.(sent, creates.length) ??
          new Response(null, { status: 404 }),
      );
    }
    if (
      /^\/api\/photos\/v1\/albums\/[^/]+\/assets$/.test(url.pathname) &&
      (init?.method ?? "GET") === "GET"
    ) {
      photoReads.push(`${url.pathname}${url.search}`);
      return Promise.resolve(
        options.assets?.(url, photoReads.length) ??
          json({ items: [], next_cursor: null }),
      );
    }
    if (
      /^\/api\/photos\/v1\/albums\/[^/]+$/.test(url.pathname) &&
      (init?.method ?? "GET") === "GET"
    ) {
      details.push(url.pathname);
      return Promise.resolve(
        options.detail?.(url, details.length) ??
          new Response(null, { status: 404 }),
      );
    }
    // The sidebar asks in the largest pages; its reads are not the ones a test scripts.
    if (
      url.pathname === "/api/photos/v1/albums" &&
      url.searchParams.has("limit")
    )
      return Promise.resolve(
        options.sidebar?.(url) ?? json({ items: [], next_cursor: null }),
      ).then((response) => response.clone());
    if (url.pathname === "/api/photos/v1/albums") {
      // The count on the switch reads the shared list beside every visit; reads are counted
      // for the member's own list.
      if (url.searchParams.get("filter") !== "shared") {
        listed.push(`${url.pathname}${url.search}`);
        albumCalls += 1;
      }
      // A clone each time: a handler may hand the same response to both lists.
      const answer =
        options.albums?.(url, albumCalls) ??
        json({ items: [], next_cursor: null });
      return Promise.resolve(answer).then((response) => response.clone());
    }
    return Promise.resolve(new Response(null, { status: 404 }));
  };
  if (options.texts)
    render(Root, {
      target: element,
      props: { ctx },
      context: new Map([[PHOTOS_TEXTS, options.texts]]),
    });
  else {
    const handle = mount(element, ctx);
    mounted.push(() => void handle.unmount());
  }
  const albumRequests = () => listed;
  return {
    element,
    ctx,
    requests,
    albumRequests,
    detailRequests: () => details,
    photoRequests: () => photoReads,
    creates,
  };
}

export const pageOf = (items: unknown[], next: string | null = null) =>
  json({ items, next_cursor: next });
