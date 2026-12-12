import { afterEach, describe, expect, it, vi } from "vitest";
import { fireEvent, screen, waitFor } from "@testing-library/svelte";
import { createTestContext } from "@stube/sdk/testing";
import type { CollectionEvent } from "@stube/sdk";
import type { TestContext } from "@stube/sdk/testing";
import { mount } from "../src/index.ts";
import { motionUrl, originalUrl, previewUrl, thumbnailUrl } from "../src/timeline.ts";

const monthRows = [
  { key: "2026-07", count: 100_000, etag: '"bucket-2026"' },
  { key: "2025-01", count: 20, etag: '"bucket-2025"' },
  { key: "2020-01", count: 10, etag: '"bucket-2020"' },
  { key: "2010-01", count: 8, etag: '"bucket-2010"' },
  { key: "2006-01", count: 4, etag: '"bucket-2006"' },
];

const asset = (id: string) => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${id.padStart(12, "0")}`,
  taken_local: "2026-07-12T10:00:00",
  w: 1200,
  h: 800,
  kind: "photo",
  favourite: false,
  thumbhash: "AQID",
  thumb_v: "v1",
});

const bucketsResponse = (buckets = monthRows, etag = '"list-v1"') =>
  new Response(JSON.stringify({ buckets }), {
    headers: { "content-type": "application/json", etag },
  });

const contentsResponse = (id: string) =>
  new Response(JSON.stringify({ items: [asset(id)] }), {
    headers: { "content-type": "application/json", etag: `"contents-${id}"` },
  });

const mounted: (() => void)[] = [];

function present<T>(value: T | null | undefined): T {
  if (value === null || value === undefined) throw new Error("expected the element to exist");
  return value;
}

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

function open(setup?: (context: TestContext) => void) {
  const element = document.createElement("div");
  document.body.append(element);
  const api: Record<string, (request: Request) => Response> = {
    "GET /api/photos/v1/timeline/buckets": () => bucketsResponse(),
  };
  for (const row of monthRows) {
    api[`GET /api/photos/v1/timeline/buckets/${row.key}`] = () =>
      contentsResponse(row.key);
  }
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  const requests: { request: Request; path: string }[] = [];
  ctx.api.fetch = (path, init) => {
    const request = new Request(new URL(path, "http://stube.test"), init);
    const pathname = new URL(path, "http://stube.test").pathname;
    requests.push({ path: pathname, request });
    const fixture = api[`${request.method} ${pathname}`];
    return Promise.resolve(fixture ? fixture(request) : new Response(null, { status: 404 }));
  };
  setup?.(ctx);
  const handle = mount(element, ctx);
  mounted.push(() => {
    void handle.unmount();
  });
  return { element, ctx, requests, api };
}

const monthPath = (key: string) => `/api/photos/v1/timeline/buckets/${key}`;

describe("Photos timeline", () => {
  it("lays_out_unloaded_months_from_counts", async () => {
    const app = open();

    await screen.findByRole("listbox", { name: "Photo timeline" });
    expect(app.requests[0]?.path).toBe("/api/photos/v1/timeline/buckets");

    for (const row of monthRows) {
      expect(app.element.querySelector(`[data-month-key="${row.key}"]`)).not.toBeNull();
      expect(app.element.querySelector(`[data-month-key="${row.key}"]`)?.getAttribute("data-count")).toBe(
        String(row.count),
      );
    }
    expect(app.requests.some(({ path }) => path === monthPath("2006-01"))).toBe(false);
    expect(app.element.querySelector('[data-month-key="2006-01"]')?.getAttribute("data-loaded")).toBe("false");
  });

  it("scrub_loads_only_target_and_neighbours", async () => {
    const app = open();
    const scrubber = await screen.findByRole("slider", { name: "Jump to month" });

    await fireEvent.input(scrubber, { target: { value: "4" } });

    await waitFor(() => {
      expect(app.requests.some(({ path }) => path === monthPath("2006-01"))).toBe(true);
    });
    expect(app.requests.some(({ path }) => path === monthPath("2010-01"))).toBe(true);
    expect(app.requests.some(({ path }) => path === monthPath("2020-01"))).toBe(false);
  });

  it("event_refreshes_month_by_etag", async () => {
    const listeners: ((event: CollectionEvent) => void)[] = [];
    const subscribe = vi.fn(
      (_collections: readonly string[], listener: (event: CollectionEvent) => void) => {
        listeners.push(listener);
        return () => {
          const index = listeners.indexOf(listener);
          if (index >= 0) listeners.splice(index, 1);
        };
      },
    );
    const app = open((ctx) => {
      ctx.events.subscribe = subscribe;
    });
    await screen.findByRole("listbox", { name: "Photo timeline" });
    await waitFor(() => {
      expect(listeners).toHaveLength(1);
    });

    listeners[0]?.({ kind: "changed", changed: { "photos/asset": { changed: "updated" } } });

    await waitFor(() => {
      expect(
        app.requests.some(
          ({ path, request }) =>
            path === "/api/photos/v1/timeline/buckets" &&
            request.headers.get("if-none-match") === '"list-v1"',
        ),
      ).toBe(true);
    });
    expect(subscribe).toHaveBeenCalledWith(["photos/asset"], expect.any(Function));
    await waitFor(() => {
      expect(
        app.requests.some(
          ({ path, request }) =>
            path === monthPath("2026-07") &&
            request.headers.get("if-none-match") === '"contents-2026-07"',
        ),
      ).toBe(true);
    });
  });

  it("end_and_pageup_move_focus", async () => {
    open();
    const grid = await screen.findByRole("listbox", { name: "Photo timeline" });
    grid.focus();
    await fireEvent.keyDown(grid, { key: "End" });

    expect(document.activeElement).toBe(grid);
    expect(grid.getAttribute("aria-activedescendant")).toBe("month-2006-01");
    await fireEvent.keyDown(grid, { key: "PageUp" });
    expect(document.activeElement).toBe(grid);
    expect(grid.getAttribute("aria-activedescendant")).toBe("month-2010-01");
  });

  it("focus_revalidates_the_bucket_etag", async () => {
    const app = open();
    await screen.findByRole("listbox", { name: "Photo timeline" });

    window.dispatchEvent(new Event("focus"));

    await waitFor(() => {
      expect(app.requests.filter(({ path }) => path === "/api/photos/v1/timeline/buckets")).toHaveLength(2);
    });
    const listRequests = app.requests.filter(({ path }) => path === "/api/photos/v1/timeline/buckets");
    expect(listRequests[1]?.request.headers.get("if-none-match")).toBe('"list-v1"');
  });

  describe("when a thumbnail cannot be shown", () => {
    const firstTile = async (app: ReturnType<typeof open>) => {
      await waitFor(() => {
        expect(app.element.querySelector('[data-month-key="2026-07"] .tile')).not.toBeNull();
      });
      return present(app.element.querySelector<HTMLElement>('[data-month-key="2026-07"] .tile'));
    };
    const box = (tile: HTMLElement) => [
      tile.style.top,
      tile.style.left,
      tile.style.width,
      tile.style.height,
    ];

    async function expectUnavailableTile(thumbhash: string | null) {
      const app = open();
      if (thumbhash === null) {
        app.api[`GET ${monthPath("2026-07")}`] = () =>
          new Response(JSON.stringify({ items: [{ ...asset("2026-07"), thumbhash: null }] }), {
            headers: { "content-type": "application/json", etag: '"contents-2026-07"' },
          });
      }
      const tile = await firstTile(app);
      const before = box(tile);
      const thumbnail = tile.querySelector<HTMLImageElement>("img.thumbnail");
      expect(thumbnail).not.toBeNull();
      expect(Boolean(tile.querySelector("img.placeholder"))).toBe(thumbhash !== null);
      const requestsBefore = app.requests.length;

      await fireEvent.error(present(thumbnail));

      await waitFor(() => {
        expect(tile.getAttribute("aria-label")).toMatch(/, preview unavailable$/);
      });
      expect(tile.textContent).toContain("Preview unavailable");
      expect(tile.querySelector("img.thumbnail")).toBeNull();
      expect(tile.querySelector("img.placeholder")).toBeNull();
      expect(box(tile)).toEqual(before);
      expect(tile.textContent).not.toMatch(/retry|failed|error/i);
      expect(tile.querySelector("button, a")).toBeNull();
      expect(app.requests.length).toBe(requestsBefore);
    }

    it("failed_thumbnail_shows_unavailable_tile", async () => {
      await expectUnavailableTile("AQID");
    });

    it("failed_thumbnail_without_thumbhash_shows_unavailable_tile", async () => {
      await expectUnavailableTile(null);
    });

    it("new_thumbnail_version_replaces_unavailable_tile", async () => {
      const listeners: ((event: CollectionEvent) => void)[] = [];
      const app = open((ctx) => {
        ctx.events.subscribe = (_collections, listener) => {
          listeners.push(listener);
          return () => undefined;
        };
      });
      const tile = await firstTile(app);
      await fireEvent.error(present(tile.querySelector("img.thumbnail")));
      await waitFor(() => {
        expect(tile.textContent).toContain("Preview unavailable");
      });

      app.api["GET /api/photos/v1/timeline/buckets"] = () =>
        bucketsResponse(
          monthRows.map((row) => (row.key === "2026-07" ? { ...row, etag: '"bucket-2026-v2"' } : row)),
          '"list-v2"',
        );
      app.api[`GET ${monthPath("2026-07")}`] = () =>
        new Response(
          JSON.stringify({ items: [{ ...asset("2026-07"), thumb_v: "v2" }] }),
          { headers: { "content-type": "application/json", etag: '"contents-2026-07-v2"' } },
        );
      await waitFor(() => {
        expect(listeners).toHaveLength(1);
      });
      listeners[0]?.({ kind: "changed", changed: { "photos/asset": { changed: "updated" } } });

      await waitFor(() => {
        const thumbnail = app.element.querySelector<HTMLImageElement>(
          '[data-month-key="2026-07"] img.thumbnail',
        );
        expect(thumbnail?.getAttribute("src")).toContain("v=v2");
      });
      const refreshed = await firstTile(app);
      expect(refreshed.textContent).not.toContain("Preview unavailable");
      expect(refreshed.getAttribute("aria-label")).not.toMatch(/preview unavailable/);

      await fireEvent.load(present(refreshed.querySelector("img.thumbnail")));
      expect(refreshed.querySelector("img.thumbnail")).not.toBeNull();
      expect(refreshed.textContent).not.toContain("Preview unavailable");
    });
  });
});

describe("Photos media URLs", () => {
  it("preview_url_uses_preview_variant", () => {
    const { api } = createTestContext({ module: { id: "photos", version: "0.1.0" } });
    const item = { ...asset("7"), kind: "photo" as const, thumb_v: "v 2" };

    const preview = new URL(previewUrl(api, item));
    const thumb = new URL(thumbnailUrl(api, item));

    expect(preview.pathname).toBe(
      "/api/photos/v1/assets/00000000-0000-7000-8000-000000000007/thumbnail/preview",
    );
    expect(preview.searchParams.get("v")).toBe("v 2");
    expect(thumb.pathname).toBe(preview.pathname.replace("/preview", "/thumb"));
  });

  it("original_url_is_versioned_by_content", () => {
    const { api } = createTestContext({ module: { id: "photos", version: "0.1.0" } });
    const item = { ...asset("7"), kind: "photo" as const, thumb_v: "v 2" };

    const original = new URL(originalUrl(api, item));

    expect(original.pathname).toBe(
      "/api/photos/v1/assets/00000000-0000-7000-8000-000000000007/original",
    );
    expect(original.searchParams.get("v")).toBe("v 2");
    expect(original.searchParams.has("include_hidden")).toBe(false);
  });

  it("motion_url_has_no_version_or_hidden_flag", () => {
    const { api } = createTestContext({ module: { id: "photos", version: "0.1.0" } });
    const item = { ...asset("7"), kind: "photo" as const, thumb_v: "v 2" };

    const motion = new URL(motionUrl(api, item));

    expect(motion.pathname).toBe(
      "/api/photos/v1/assets/00000000-0000-7000-8000-000000000007/motion",
    );
    expect(motion.search).toBe("");
  });
});
