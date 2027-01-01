import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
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
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag },
  });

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
      return Promise.resolve(
        json({ buckets: [{ key: "2026-07", count, etag: '"b"' }] }, '"l"'),
      );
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
    expect(
      document
        .querySelector('[data-month-key="2026-07"]')
        ?.getAttribute("data-loaded"),
    ).toBe("true");
  });
}

const options = () => [
  ...document.querySelectorAll<HTMLElement>('[role="option"]'),
];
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
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(
      document.documentElement.clientWidth,
    );
    expect(grid.scrollWidth).toBeLessThanOrEqual(grid.clientWidth);
    for (const rect of rects())
      expect(rect.right).toBeLessThanOrEqual(
        grid.getBoundingClientRect().right + 0.5,
      );
  });

  it("tiles_meet_touch_target_at_390", async () => {
    await openAt(390);
    for (const rect of rects()) {
      expect(rect.width).toBeGreaterThanOrEqual(44);
      expect(rect.height).toBeGreaterThanOrEqual(44);
      expect(Math.abs(rect.width - rect.height)).toBeLessThan(1);
    }
  });

  it("desktop_rows_keep_each_photo_in_proportion_at_1280", async () => {
    await openAt(1280);
    for (const rect of rects()) {
      expect(rect.height).toBeLessThanOrEqual(176);
      expect(rect.width / rect.height).toBeGreaterThan(0.49);
    }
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
      const frame = () =>
        new Promise((resolve) => requestAnimationFrame(resolve));
      const emulate = async () => {
        while (running) {
          const reserved =
            getComputedStyle(grid).scrollbarGutter.startsWith("stable");
          const overflowing = grid.scrollHeight > grid.clientHeight;
          grid.style.borderRightWidth =
            reserved || overflowing ? `${String(SCROLLBAR)}px` : "0px";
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
        expect(
          seen.size,
          `width settles at a window height of ${String(height)}`,
        ).toBe(1);
      }
      // The scroller keeps one width whatever the content does, and the measures stay few.
      expect(widths.size).toBe(1);
      expect(worst).toBeLessThanOrEqual(2);
    } finally {
      running = false;
      window.ResizeObserver = Native;
    }
  }, 60_000);

  describe("phone scrubber", () => {
    const rail = () => document.querySelector<HTMLElement>(".rail");
    const slider = () => {
      const input = document.querySelector<HTMLInputElement>(
        'input[type="range"]',
      );
      if (!input) throw new Error("expected the scrubber");
      return input;
    };
    /** Opens this many months of two photos each, the newest first, and waits until the scrubber has them all. */
    async function openMonths(width: number, count = 6) {
      await page.viewport(width, 844);
      const keys = Array.from(
        { length: count },
        (_, n) =>
          `${String(2030 - Math.floor(n / 12))}-${String(12 - (n % 12)).padStart(2, "0")}`,
      );
      const element = document.createElement("div");
      document.body.append(element);
      const ctx = createTestContext({
        module: { id: "photos", version: "0.1.0" },
      });
      ctx.api.fetch = (path) => {
        const url = new URL(path, location.origin);
        if (url.pathname === "/api/photos/v1/timeline/buckets")
          return Promise.resolve(
            json(
              { buckets: keys.map((key) => ({ key, count: 2, etag: '"b"' })) },
              '"l"',
            ),
          );
        const key = keys.find((candidate) =>
          url.pathname.endsWith(`/${candidate}`),
        );
        if (key) {
          const items = [1, 2].map((n) => ({
            ...tile(n),
            id: `${tile(n).id.slice(0, -4)}${key.slice(-2)}${String(n).padStart(2, "0")}`,
            taken_local: `${key}-12T10:00:0${String(n)}`,
          }));
          return Promise.resolve(json({ items }, '"c"'));
        }
        return Promise.resolve(json({}, '"x"'));
      };
      const handle = mount(element, ctx);
      element.style.height = "100vh";
      mounted.push(() => {
        void handle.unmount();
      });
      await waitFor(() => {
        expect(options().length).toBeGreaterThan(0);
        expect(slider().max).toBe(String(count - 1));
      });
    }

    const canvas = () =>
      document.querySelector(".tile-canvas")?.getBoundingClientRect();
    const strip = (): HTMLElement => {
      const node = rail();
      if (!node) throw new Error("expected the rail");
      return node;
    };
    const opacity = () => getComputedStyle(strip()).opacity;
    const atTheEdge = () =>
      document.elementFromPoint(window.innerWidth - 20, window.innerHeight / 2);
    /** The middle of the thumb, which runs from its own half below the top to its half above the bottom. */
    const thumb = () => {
      const box = slider().getBoundingClientRect();
      const along = Number(slider().value) / Number(slider().max);
      return {
        x: box.left + box.width / 2,
        y: box.top + 22 + along * (box.height - 44),
      };
    };
    const atTheThumb = () => document.elementFromPoint(thumb().x, thumb().y);
    /** Drags the thumb from where it is to this far below the slider's top. */
    async function dragThumb(to: number) {
      const box = slider().getBoundingClientRect();
      const x = box.width / 2;
      await userEvent.dragAndDrop(slider(), slider(), {
        sourcePosition: { x, y: thumb().y - box.top },
        targetPosition: { x, y: to },
        force: true,
      });
    }
    const timeline = () => {
      const grid = document.querySelector<HTMLElement>(".timeline");
      if (!grid) throw new Error("expected the grid");
      return grid;
    };

    it("the_photos_use_the_whole_width_with_the_same_margin_on_both_sides", async () => {
      await openMonths(390);

      // Nothing takes a column: no strip beside the grid and no scrollbar of its own.
      expect(timeline().offsetWidth - timeline().clientWidth).toBe(0);
      expect(Math.round(canvas()?.left ?? 0)).toBe(12);
      expect(Math.round(canvas()?.right ?? 0)).toBe(390 - 12);
    });

    it("the_strip_is_out_of_sight_and_takes_no_taps_at_rest", async () => {
      await openMonths(390);

      await waitFor(
        () => {
          expect(opacity()).toBe("0");
        },
        { timeout: 4000 },
      );
      expect(atTheEdge()?.closest(".rail")).toBeNull();
    });

    it("scrolling_shows_it_with_the_month_beside_the_thumb_and_it_goes_again", async () => {
      await openMonths(390);
      await waitFor(
        () => {
          expect(opacity()).toBe("0");
        },
        { timeout: 4000 },
      );

      timeline().scrollTop = 400;

      await waitFor(() => {
        expect(opacity()).toBe("1");
      });
      const label = rail()?.querySelector<HTMLElement>(".bubble");
      expect(label?.classList.contains("shown")).toBe(true);
      expect(label?.textContent).toMatch(/^[A-Z][a-z]+ 2030$/);
      expect(atTheThumb()).toBe(slider());
      await waitFor(
        () => {
          expect(opacity()).toBe("0");
        },
        { timeout: 4000 },
      );
    });

    it("only_the_thumb_takes_touches_and_the_rest_of_the_strip_reaches_the_photos", async () => {
      await openMonths(390, 60);
      timeline().scrollTop = 40;
      await waitFor(() => {
        expect(opacity()).toBe("1");
      });
      const box = slider().getBoundingClientRect();

      // The newest month is shown, so the thumb is at the top: a swipe or a tap lower down is the grid's.
      expect(atTheThumb()).toBe(slider());
      for (const y of [box.top + box.height / 2, box.bottom - 30]) {
        const hit = document.elementFromPoint(window.innerWidth - 20, y);
        expect(hit?.closest(".rail")).toBeNull();
        expect(hit?.closest(".timeline")).not.toBeNull();
      }
    });

    it("dragging_the_thumb_changes_the_month", async () => {
      await openMonths(390, 60);
      slider().focus();

      await dragThumb(slider().getBoundingClientRect().height / 2);

      await waitFor(() => {
        expect(Number(slider().value)).toBeGreaterThan(20);
      });
      expect(timeline().scrollTop).toBeGreaterThan(0);
    });

    it("focus_keeps_it_in_sight", async () => {
      await openMonths(390);

      slider().focus();

      await new Promise((resolve) => setTimeout(resolve, 2000));
      expect(opacity()).toBe("1");
      expect(slider().getBoundingClientRect().width).toBeGreaterThanOrEqual(24);
    });

    it("it_does_not_fade_where_motion_is_reduced", async () => {
      await openMonths(390);
      document.documentElement.dataset["motion"] = "reduce";

      try {
        expect(getComputedStyle(strip()).transitionDuration).toBe("0s");
      } finally {
        delete document.documentElement.dataset["motion"];
      }
    });

    it("scrolling_shows_no_strip_where_everything_fits_on_about_one_screen", async () => {
      await openMonths(390, 3);

      timeline().scrollTop = 40;
      await new Promise((resolve) => setTimeout(resolve, 200));

      expect(opacity()).toBe("0");
      expect(atTheEdge()?.closest(".rail")).toBeNull();
    });

    it("scrubber_thumb_meets_touch_target_at_390", async () => {
      await openMonths(390, 60);
      slider().focus();
      const box = slider().getBoundingClientRect();

      expect(box.width).toBeGreaterThanOrEqual(44);
      // The thumb sits at the top for the newest month. A press 40 px down the rail lands on it, so the
      // value stays: with a thumb under 44 px the press would be on the track and jump to a later month.
      await userEvent.click(slider(), {
        position: { x: box.width / 2, y: 40 },
      });
      await new Promise((resolve) => setTimeout(resolve, 100));
      expect(slider().value).toBe("0");
    });

    for (const width of [360, 390]) {
      it(`no_horizontal_scroll_with_rail_at_${String(width)}`, async () => {
        await openMonths(width);
        const grid = document.querySelector<HTMLElement>('[role="listbox"]');
        if (!grid) throw new Error("expected the grid");

        expect(rail()).not.toBeNull();
        expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(
          document.documentElement.clientWidth,
        );
        expect(grid.scrollWidth).toBeLessThanOrEqual(grid.clientWidth);
        expect(rail()?.getBoundingClientRect().right).toBeLessThanOrEqual(
          window.innerWidth + 0.5,
        );
        for (const rect of rects())
          expect(Math.abs(rect.width - rect.height)).toBeLessThan(1);
      });
    }

    it("scrubber_vertical_orientation_newest_on_top", async () => {
      await openMonths(390);
      slider().focus();
      const box = slider().getBoundingClientRect();

      expect(box.height).toBeGreaterThan(box.width);
      // To the bottom of its run is the oldest month. The grid shows it too: the last month is too short to
      // scroll to the top of the grid, and the thumb still stays on it.
      await dragThumb(box.height - 22);
      await waitFor(() => {
        expect(slider().value).toBe("5");
      });
      await new Promise((resolve) => setTimeout(resolve, 200));
      expect(slider().value).toBe("5");
      // And near the top the newest.
      await dragThumb(4);
      await waitFor(() => {
        expect(slider().value).toBe("0");
      });
    });
  });
});
