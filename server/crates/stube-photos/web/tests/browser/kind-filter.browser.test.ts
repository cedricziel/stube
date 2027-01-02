import { afterEach, describe, expect, it } from "vitest";
import { screen, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

interface Tile {
  id: string;
  taken_local: string;
  w: number;
  h: number;
  kind: "photo" | "video";
  favourite: boolean;
  archived: boolean;
  thumbhash: null;
  thumb_v: string;
}

const tile = (n: number, kind: "photo" | "video"): Tile => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  taken_local: `2026-07-12T10:00:0${String(n)}`,
  w: 1200,
  h: 800,
  kind,
  favourite: false,
  archived: false,
  thumbhash: null,
  thumb_v: "v1",
});

const mounted: (() => void)[] = [];

afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

const json = (body: unknown, etag: string) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

/** A library the server filters by `kind`, as it does. */
function start(items: Tile[], route = "/") {
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route,
  });
  ctx.api.fetch = (path) => {
    const url = new URL(path, location.origin);
    const kind = url.searchParams.get("kind");
    const shown = items.filter((item) => !kind || item.kind === kind);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json(
          {
            buckets: shown.length
              ? [
                  {
                    key: "2026-07",
                    count: shown.length,
                    etag: `"b-${kind ?? "all"}"`,
                  },
                ]
              : [],
          },
          `"l-${kind ?? "all"}"`,
        ),
      );
    if (url.pathname === "/api/photos/v1/timeline/buckets/2026-07")
      return Promise.resolve(json({ items: shown }, `"c-${kind ?? "all"}"`));
    return Promise.resolve(json({}, '"x"'));
  };
  const handle = mount(element, ctx);
  element.style.height = "100vh";
  mounted.push(() => {
    void handle.unmount();
  });
  return ctx;
}

const options = () => [...document.querySelectorAll('[role="option"]')];
const radio = (name: string) =>
  screen.getByRole<HTMLInputElement>("radio", { name });

describe("Photos media type filter in a real browser", () => {
  it("kind_filter_by_keyboard", async () => {
    await page.viewport(1280, 844);
    start([
      tile(1, "photo"),
      tile(2, "video"),
      tile(3, "photo"),
      tile(4, "video"),
    ]);
    await waitFor(() => {
      expect(options()).toHaveLength(4);
    });
    radio("All").focus();
    expect(document.activeElement).toBe(radio("All"));

    await userEvent.keyboard("{ArrowRight}");
    await waitFor(() => {
      expect(radio("Photos").checked).toBe(true);
      expect(options()).toHaveLength(2);
    });
    expect(
      options().every((option) =>
        option.getAttribute("aria-label")?.startsWith("Photo"),
      ),
    ).toBe(true);
    expect(document.activeElement).toBe(radio("Photos"));

    await userEvent.keyboard("{ArrowRight}");
    await waitFor(() => {
      expect(radio("Videos").checked).toBe(true);
      expect(options()).toHaveLength(2);
    });
    expect(
      options().every((option) =>
        option.getAttribute("aria-label")?.startsWith("Video"),
      ),
    ).toBe(true);

    await userEvent.keyboard("{ArrowLeft}{ArrowLeft}");
    await waitFor(() => {
      expect(radio("All").checked).toBe(true);
      expect(options()).toHaveLength(4);
    });
  });

  it("header_fits_at_narrow_width", async () => {
    await page.viewport(360, 740);
    start([tile(1, "photo"), tile(2, "video")]);
    await waitFor(() => {
      expect(options()).toHaveLength(2);
    });
    await userEvent.click(screen.getByRole("button", { name: "Select" }));
    await screen.findByRole("button", { name: /^Select July 2026$/ });

    const header = document.querySelector<HTMLElement>("header.topbar");
    if (!header) throw new Error("expected the header");
    const box = header.getBoundingClientRect();
    const parts = [
      ...header.querySelectorAll<HTMLElement>("h1, .filters, button, .count"),
    ].filter(
      (part) =>
        getComputedStyle(part).visibility !== "hidden" &&
        part.getBoundingClientRect().width > 0 &&
        (part.closest(".filters") === null || part.matches(".filters")),
    );
    expect(parts.length).toBeGreaterThanOrEqual(3);
    for (const part of parts) {
      const rect = part.getBoundingClientRect();
      expect(rect.width).toBeGreaterThan(0);
      expect(rect.height).toBeGreaterThan(0);
      expect(rect.left).toBeGreaterThanOrEqual(box.left - 0.5);
      expect(rect.right).toBeLessThanOrEqual(box.right + 0.5);
    }
    // No two header parts overlap.
    const rects = parts.map((part) => part.getBoundingClientRect());
    rects.forEach((a, i) => {
      rects.slice(i + 1).forEach((b) => {
        const across = a.left < b.right - 0.5 && b.left < a.right - 0.5;
        const down = a.top < b.bottom - 0.5 && b.top < a.bottom - 0.5;
        expect(across && down).toBe(false);
      });
    });
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(
      document.documentElement.clientWidth,
    );
    expect(header.scrollWidth).toBeLessThanOrEqual(header.clientWidth);

    // Every control can be reached by keyboard and is on screen when it has the focus.
    const reached = new Set<string>();
    for (let step = 0; step < 14; step += 1) {
      await userEvent.tab();
      const active = document.activeElement;
      if (active instanceof HTMLElement && header.contains(active)) {
        const rect = active.getBoundingClientRect();
        expect(rect.right).toBeLessThanOrEqual(box.right + 0.5);
        reached.add(active.getAttribute("aria-label") ?? active.textContent);
      }
    }
    // The selection bar is one tab stop. The month scrubber is the phone rail at this width.
    expect([...reached]).toEqual(["Leave selection"]);
    expect(document.querySelector(".rail input[type=range]")).not.toBeNull();
  });
});
