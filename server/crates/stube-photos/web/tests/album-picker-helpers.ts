import { render, screen, within } from "@testing-library/svelte";
import type { ApiAccess } from "@stube/sdk";
import AlbumPicker from "../src/AlbumPicker.svelte";
import type { AlbumSummary, PickerOutcome } from "../src/albums.ts";
import { album, json, pageOf } from "./albums-helpers.ts";

export const made = (n: number, title: string) =>
  json(
    {
      ...album(n, { title }),
      sort: "manual",
      revision: 1,
      created_at: "2026-07-12T10:00:00Z",
    },
    { status: 201 },
  );

interface World {
  readonly lists?: (url: URL, count: number) => Response | Promise<Response>;
  readonly create?: (count: number) => Response | Promise<Response>;
  /** The albums others share with the member; none by default. `lists` answers only for their own. */
  readonly shared?: (url: URL) => Response | Promise<Response>;
  readonly detail?: () => Response | Promise<Response>;
  readonly members?: () => Response;
}

/** An api over a small server: the album list and `POST /albums`; every request is kept. */
export function world({ lists, create, shared, detail, members }: World = {}) {
  const requests: string[] = [];
  /** The reads of the albums others share, kept apart from what the member's own albums need. */
  const sharedReads: string[] = [];
  const posts: unknown[] = [];
  let listed = 0;
  const api: ApiAccess = {
    mediaUrl: (path) => path,
    fetch: (target, init) => {
      const url = new URL(target, "http://stube.test");
      const ofOthers = url.searchParams.get("filter") === "shared";
      (ofOthers ? sharedReads : requests).push(
        `${init?.method ?? "GET"} ${url.pathname}${url.search}`,
      );
      if (url.pathname === "/api/photos/v1/albums" && init?.method === "POST") {
        posts.push(
          JSON.parse(typeof init.body === "string" ? init.body : "null"),
        );
        return Promise.resolve(create?.(posts.length) ?? made(9, "Holiday"));
      }
      if (ofOthers) return Promise.resolve(shared?.(url) ?? pageOf([]));
      if (url.pathname === "/api/v1/household/members" && members)
        return Promise.resolve(members());
      if (/^\/api\/photos\/v1\/albums\/[^/]+$/.test(url.pathname) && detail)
        return Promise.resolve(detail());
      if (url.pathname === "/api/photos/v1/albums") {
        listed += 1;
        return Promise.resolve(
          lists?.(url, listed) ?? pageOf([album(1), album(2)]),
        );
      }
      return Promise.resolve(new Response(null, { status: 404 }));
    },
  };
  return { api, requests, sharedReads, posts };
}

export function mountPicker(
  api: ApiAccess,
  onsubmit: (album: AlbumSummary) => Promise<PickerOutcome>,
  extra: { signal?: AbortSignal } = {},
) {
  return render(AlbumPicker, {
    open: true,
    api,
    signal: extra.signal ?? new AbortController().signal,
    onsubmit,
  });
}

export const dialog = () =>
  screen.getByRole("dialog", { name: "Add to album" });
export const radios = () => within(dialog()).getAllByRole("radio");
export const add = () =>
  within(dialog()).getByRole("button", { name: /^(Add|Retry)$/ });
export const ok = (): Promise<PickerOutcome> => Promise.resolve({ ok: true });
