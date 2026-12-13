import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const tile = (n: number) => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  taken_local: `2026-07-12T10:00:${String(n).padStart(2, "0")}`,
  w: 1200,
  h: 800,
  kind: "photo",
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
  new Response(JSON.stringify(body), { headers: { "content-type": "application/json", etag } });

/** Opens this many photos in a window this wide and waits until the month is loaded. */
async function openAt(width: number, count = 12) {
  await page.viewport(width, 844);
  const items = Array.from({ length: count }, (_, n) => tile(n + 1));
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.fetch = (path) => {
    const url = new URL(path, location.origin);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(json({ buckets: [{ key: "2026-07", count, etag: '"b"' }] }, '"l"'));
    if (url.pathname === "/api/photos/v1/timeline/buckets/2026-07")
      return Promise.resolve(json({ items }, '"c"'));
    return Promise.resolve(json({}, '"x"'));
  };
  const handle = mount(element, ctx);
  element.style.height = "100vh";
  mounted.push(() => {
    void handle.unmount();
  });
  await waitFor(() => {
    expect(options().length).toBeGreaterThan(0);
    expect(document.querySelector('[data-month-key="2026-07"]')?.getAttribute("data-loaded")).toBe("true");
  });
}

const options = () => [...document.querySelectorAll<HTMLElement>('[role="option"]')];
const rects = () => options().map((option) => option.getBoundingClientRect());
/** How many tiles sit in the first row. */
const columns = () => {
  const [first, ...rest] = rects();
  if (!first) return 0;
  return 1 + rest.filter((rect) => Math.abs(rect.top - first.top) < 1).length;
};

describe("Photos phone grid in a real browser", () => {
  it("grid_has_three_columns_at_390", async () => {
    await openAt(390);
    expect(columns()).toBe(3);
  });

  it("grid_has_four_columns_at_720", async () => {
    await openAt(720);
    expect(columns()).toBe(4);
  });

  it("no_horizontal_scroll_at_390", async () => {
    await openAt(390);
    const grid = document.querySelector<HTMLElement>('[role="listbox"]');
    if (!grid) throw new Error("expected the grid");
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(document.documentElement.clientWidth);
    expect(grid.scrollWidth).toBeLessThanOrEqual(grid.clientWidth);
    for (const rect of rects()) expect(rect.right).toBeLessThanOrEqual(grid.getBoundingClientRect().right + 0.5);
  });

  it("tiles_meet_touch_target_at_390", async () => {
    await openAt(390);
    for (const rect of rects()) {
      expect(rect.width).toBeGreaterThanOrEqual(44);
      expect(rect.height).toBeGreaterThanOrEqual(44);
      expect(Math.abs(rect.width - rect.height)).toBeLessThan(1);
    }
  });

  it("desktop_columns_unchanged_at_1280", async () => {
    await openAt(1280);
    // The grid keeps floor(width / 192) columns of 192 px, counted on the scroller's own width.
    const grid = document.querySelector<HTMLElement>('[role="listbox"]');
    expect(columns()).toBe(Math.floor((grid?.clientWidth ?? 0) / 192));
    for (const rect of rects()) expect(rect.height).toBeCloseTo(192, 0);
  });

  it("no_resize_loop_with_classic_scrollbars_near_viewport_height", async () => {
    // Headless Chromium hides every scrollbar, styled ones included, so a classic 15 px scrollbar is
    // stood in for by a transparent right border on the scroller: present when the content overflows
    // (as a classic scrollbar is), or always when the scroller reserves the gutter.
    const SCROLLBAR = 15;
    const Native = window.ResizeObserver;
    let callbacks = 0;
    window.ResizeObserver = class extends Native {
      constructor(callback: ResizeObserverCallback) {
        super((entries, observer) => {
          callbacks += 1;
          callback(entries, observer);
        });
      }
    };
    let running = true;
    try {
      // Four rows of four, in a window whose rows are about 208 px tall.
      await openAt(880, 16);
      const element = document.body.firstElementChild as HTMLElement;
      const grid = document.querySelector<HTMLElement>('[role="listbox"]');
      if (!grid) throw new Error("expected the grid");
      grid.style.borderRight = `${String(SCROLLBAR)}px solid transparent`;
      const frame = () => new Promise((resolve) => requestAnimationFrame(resolve));
      const emulate = async () => {
        while (running) {
          const reserved = getComputedStyle(grid).scrollbarGutter.startsWith("stable");
          const overflowing = grid.scrollHeight > grid.clientHeight;
          grid.style.borderRightWidth = reserved || overflowing ? `${String(SCROLLBAR)}px` : "0px";
          await frame();
        }
      };
      void emulate();
      // The content's height with room to spare, then every window height around it, one pixel apart.
      element.style.height = "3000px";
      for (let n = 0; n < 6; n += 1) await frame();
      const month = document.querySelector<HTMLElement>(".month");
      if (!month) throw new Error("expected the month");
      const content = Math.round(
        month.getBoundingClientRect().bottom -
          grid.getBoundingClientRect().top +
          Number.parseFloat(getComputedStyle(grid).paddingBottom),
      );
      let worst = 0;
      const widths = new Set<number>();
      // What surrounds the scroller (the header), so a height can be chosen for the scroller itself.
      const chrome = element.offsetHeight - grid.clientHeight;
      for (let around = content - 30; around <= content + 6; around += 2) {
        const height = around + chrome;
        element.style.height = `${String(height)}px`;
        for (let n = 0; n < 3; n += 1) await frame();
        callbacks = 0;
        const seen = new Set<number>();
        for (let n = 0; n < 8; n += 1) {
          await frame();
          seen.add(grid.clientWidth);
        }
        worst = Math.max(worst, callbacks);
        for (const width of seen) widths.add(width);
        expect(seen.size, `width settles at a window height of ${String(height)}`).toBe(1);
      }
      // The scroller keeps one width whatever the content does, and the measures stay few.
      expect(widths.size).toBe(1);
      expect(worst).toBeLessThanOrEqual(2);
    } finally {
      running = false;
      window.ResizeObserver = Native;
    }
  }, 60_000);
});
