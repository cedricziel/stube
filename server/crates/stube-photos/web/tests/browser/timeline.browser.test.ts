import { afterEach, describe, expect, it } from "vitest";
import { fireEvent, screen, waitFor } from "@testing-library/svelte";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";

const monthRows = Array.from({ length: 240 }, (_, index) => {
  const date = new Date(Date.UTC(2026, 6 - index, 1));
  return {
    key: `${String(date.getUTCFullYear())}-${String(date.getUTCMonth() + 1).padStart(2, "0")}`,
    count: index < 160 ? 417 : 416,
    etag: `"bucket-${String(index)}"`,
  };
});

const mounted: (() => void)[] = [];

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
    const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.fetch = (path, init) => {
      const request = new Request(new URL(path, location.origin), init);
      const url = new URL(request.url);
      calls.push(url.pathname);
      if (url.pathname === "/api/photos/v1/timeline/buckets")
        return Promise.resolve(new Response(JSON.stringify({ buckets: monthRows }), {
          headers: { "content-type": "application/json", etag: '"list-100k"' },
        }));
      return Promise.resolve(new Response(JSON.stringify({ items: [] }), {
        headers: { "content-type": "application/json", etag: request.headers.get("if-none-match") ?? '"empty"' },
      }));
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
});
