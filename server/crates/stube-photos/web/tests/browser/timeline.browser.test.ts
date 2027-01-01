import { afterEach, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor } from "@testing-library/svelte";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const monthRows = Array.from({ length: 240 }, (_, index) => {
  const date = new Date(Date.UTC(2026, 6 - index, 1));
  return {
    key: `${String(date.getUTCFullYear())}-${String(date.getUTCMonth() + 1).padStart(2, "0")}`,
    count: index < 160 ? 417 : 416,
    etag: `"bucket-${String(index)}"`,
  };
});

const mounted: (() => void)[] = [];

function present<T>(value: T | null | undefined): T {
  if (value === null || value === undefined)
    throw new Error("expected the element to exist");
  return value;
}

afterEach(() => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
});

describe("Photos timeline browser behavior", () => {
  it("timeline_scrubs_100k_fixture", async () => {
    const element = document.createElement("div");
    element.style.height = "100vh";
    document.body.append(element);
    const calls: string[] = [];
    const ctx = createTestContext({
      module: { id: "photos", version: "0.1.0" },
    });
    ctx.api.fetch = (path, init) => {
      const request = new Request(new URL(path, location.origin), init);
      const url = new URL(request.url);
      calls.push(url.pathname);
      if (url.pathname === "/api/photos/v1/timeline/buckets")
        return Promise.resolve(
          new Response(JSON.stringify({ buckets: monthRows }), {
            headers: {
              "content-type": "application/json",
              etag: '"list-100k"',
            },
          }),
        );
      return Promise.resolve(
        new Response(JSON.stringify({ items: [] }), {
          headers: {
            "content-type": "application/json",
            etag: request.headers.get("if-none-match") ?? '"empty"',
          },
        }),
      );
    };
    const handle = mount(element, ctx);
    mounted.push(() => {
      void handle.unmount();
    });

    const grid = await screen.findByRole("listbox", { name: "Photo timeline" });
    const scrubber = screen.getByRole("slider", { name: "Jump to month" });
    await fireEvent.input(scrubber, { target: { value: "239" } });

    await waitFor(() => {
      expect(calls).toContain("/api/photos/v1/timeline/buckets/2006-08");
    });
    expect(grid.querySelector('[data-month-key="2006-08"]')).not.toBeNull();
    expect(calls).toContain("/api/photos/v1/timeline/buckets/2006-09");
    expect(calls).not.toContain("/api/photos/v1/timeline/buckets/2016-01");
  });

  it("unavailable_tile_preserves_layout", async () => {
    const element = document.createElement("div");
    element.style.height = "100vh";
    document.body.append(element);
    const ctx = createTestContext({
      module: { id: "photos", version: "0.1.0" },
    });
    ctx.api.mediaUrl = (path) => `/__missing__${path}`;
    ctx.api.fetch = (path, init) => {
      const url = new URL(
        new Request(new URL(path, location.origin), init).url,
      );
      if (url.pathname === "/api/photos/v1/timeline/buckets")
        return Promise.resolve(
          new Response(
            JSON.stringify({
              buckets: [{ key: "2026-07", count: 1, etag: '"b"' }],
            }),
            {
              headers: { "content-type": "application/json", etag: '"list"' },
            },
          ),
        );
      return Promise.resolve(
        new Response(
          JSON.stringify({
            items: [
              {
                id: "stube:photos:asset:00000000-0000-7000-8000-000000000001",
                taken_local: "2026-07-12T10:00:00",
                w: 1200,
                h: 800,
                kind: "photo",
                favourite: false,
                thumbhash: null,
                thumb_v: "v1",
              },
            ],
          }),
          { headers: { "content-type": "application/json", etag: '"c"' } },
        ),
      );
    };
    const handle = mount(element, ctx);
    mounted.push(() => {
      void handle.unmount();
    });

    const tile = await waitFor(() => {
      return present(element.querySelector<HTMLElement>(".tile"));
    });
    const unavailable = await waitFor(() => {
      return present(tile.querySelector<HTMLElement>(".unavailable"));
    });

    // In rows the grid spaces the tiles, so a tile draws to its own edges.
    const outer = tile.getBoundingClientRect();
    const inner = unavailable.getBoundingClientRect();
    expect(inner.left).toBeCloseTo(outer.left, 1);
    expect(inner.top).toBeCloseTo(outer.top, 1);
    expect(inner.width).toBeCloseTo(outer.width, 1);
    expect(inner.height).toBeCloseTo(outer.height, 1);
    const style = getComputedStyle(unavailable);
    expect(style.backgroundColor).not.toBe("");
    expect(style.backgroundColor).not.toBe("rgba(0, 0, 0, 0)");
    expect(style.color).not.toBe("");
    expect(style.color).not.toBe("rgba(0, 0, 0, 0)");
  });
});
