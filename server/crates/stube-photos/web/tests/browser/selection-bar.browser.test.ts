import { afterEach, describe, expect, it } from "vitest";
import { render, screen, waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import BarHarness from "./BarHarness.svelte";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const mounted: (() => void)[] = [];
afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

const photo = (n: number) => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  // Its own minute: a tile's label must stay unique, or a click on it can match the others.
  taken_local: `2026-09-12 10:${String(n % 60).padStart(2, "0")}:00.0`,
  w: 320,
  h: 240,
  kind: "photo",
  favourite: false,
  archived: false,
  thumbhash: null,
  thumb_v: "1",
});
const json = (body: unknown) =>
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag: '"x"' },
  });

async function open(width: number) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  document.body.append(element);
  const ctx = createTestContext({ module: { id: "photos", version: "0.1.0" } });
  ctx.api.fetch = (target) => {
    const url = new URL(target, location.origin);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(
        json({ buckets: [{ key: "2026-09", count: 3, etag: '"a"' }] }),
      );
    if (url.pathname.includes("/timeline/buckets/"))
      return Promise.resolve(json({ items: [photo(1), photo(2), photo(3)] }));
    return Promise.resolve(json({ items: [], albums: [] }));
  };
  const handle = mount(element, ctx);
  element.style.height = "100vh";
  mounted.push(() => void handle.unmount());
  await waitFor(() => {
    expect(tiles()).toHaveLength(3);
  });
}

const tiles = () => [
  ...document.querySelectorAll<HTMLElement>('[role="listbox"] [role="option"]'),
];
const bar = () => screen.queryByRole("toolbar", { name: "Selection" });
const select = () => screen.getByRole("button", { name: "Select" });
const gridTop = () =>
  document.querySelector('[role="listbox"]')?.getBoundingClientRect().top;
const inBar = () =>
  [
    ...(bar()?.querySelectorAll<HTMLElement>(
      ":scope > button, :scope > span",
    ) ?? []),
  ]
    // The More wrapper has no box of its own: its button stands for it.
    .map((each) =>
      each.matches(".more") ? (each.querySelector("button") ?? each) : each,
    )
    .filter((each) => each.getBoundingClientRect().width > 0);

const names = () =>
  inBar().flatMap((each) => {
    if (each.matches(".count")) return [each.textContent.trim()];
    const control = each.matches("button")
      ? each
      : each.querySelector("button");
    return control
      ? [control.getAttribute("aria-label") ?? control.textContent.trim()]
      : [];
  });

async function choose(count: number) {
  await userEvent.click(select());
  for (const tile of tiles().slice(0, count)) await userEvent.click(tile);
}

describe("The selection bar", () => {
  for (const width of [390, 1280]) {
    it(`takes_the_toolbars_place_without_moving_the_grid_at_${String(width)}`, async () => {
      await open(width);
      const before = gridTop();

      await choose(2);

      expect(gridTop()).toBe(before);
      expect(screen.queryByRole("button", { name: "Upload" })).toBeNull();
      expect(screen.queryByRole("button", { name: "Select" })).toBeNull();
      expect(screen.queryByRole("radiogroup")).toBeNull();
      await waitFor(() => {
        const rows = new Set(
          inBar().map((each) => {
            const box = each.getBoundingClientRect();
            return Math.round((box.top + box.bottom) / 2);
          }),
        );
        expect(rows.size).toBe(1);
      });
      for (const each of inBar()) {
        expect(each.getBoundingClientRect().right).toBeLessThanOrEqual(width);
        expect(each.getBoundingClientRect().height).toBeLessThanOrEqual(48);
      }
      await userEvent.click(
        screen.getByRole("button", { name: "Leave selection" }),
      );
      expect(bar()).toBeNull();
      expect(gridTop()).toBe(before);
      await waitFor(() => {
        expect(document.activeElement).toBe(select());
      });
    });
  }

  it("keeps_what_does_not_fit_in_more", async () => {
    await open(390);
    await choose(2);

    const more = await screen.findByRole("button", { name: "More" });
    await userEvent.click(more);

    const offered = [
      ...document.querySelectorAll(
        '[role="menu"]:popover-open [role="menuitem"]',
      ),
    ];
    expect(offered.map((each) => each.textContent.trim())).toContain(
      "Select September 2026",
    );
    await userEvent.keyboard("{Escape}");
    expect(bar()).not.toBeNull();
  });

  it("a_phone_keeps_both_main_actions_in_a_compact_bar", async () => {
    await open(390);
    await choose(2);
    await screen.findByRole("button", { name: "Download" });

    await waitFor(() => {
      expect(names()).toEqual([
        "Leave selection",
        "2 selected",
        "Add to album",
        "Download",
        "More",
      ]);
    });
    // The number alone does not say what it counts.
    expect(document.querySelector(".count")?.textContent.trim()).toBe(
      "2 selected",
    );
    expect(
      document.querySelector<HTMLElement>(".count")?.getBoundingClientRect()
        .width,
    ).toBeGreaterThan(40);
    const download = screen.getByRole("button", { name: "Download" });
    expect(download.getAttribute("aria-label")).toBe("Download");
    expect(download.textContent.trim()).toBe("");
  });

  it("the_actions_come_in_one_order", async () => {
    await open(1280);
    await choose(2);
    await screen.findByRole("button", { name: "Download" });

    await waitFor(() => {
      expect(names().slice(2)).toEqual([
        "Add to album",
        "Download",
        "Favourite",
        "Archive",
        "Select September 2026",
      ]);
    });
  });

  it("what_download_says_can_be_closed", async () => {
    await open(390);
    await choose(2);
    const download = await screen.findByRole("button", { name: "Download" });
    await userEvent.click(download);

    await userEvent.click(
      await screen.findByRole("button", { name: "Close message" }),
    );

    expect(
      document.querySelector("[data-download-note]:not(.empty)"),
    ).toBeNull();
    expect(document.activeElement).toBe(download);
  });

  it("measures_again_for_a_button_that_arrives_while_it_is_measuring", async () => {
    await page.viewport(800, 844);
    const view = render(BarHarness);
    const toolbar = await screen.findByRole("toolbar", { name: "Selection" });
    let arrived = false;
    const observer = new MutationObserver(() => {
      if (arrived || toolbar.querySelectorAll(":scope > button").length === 4)
        return;
      arrived = true;
      void view.rerender({ late: true });
    });
    observer.observe(toolbar, { childList: true });
    // Narrow enough that the bar has to take an action out, which is when the button arrives.
    (view.container.firstElementChild as HTMLElement).style.inlineSize =
      "420px";

    await waitFor(() => {
      expect(
        screen.getByRole("button", { name: "Download these photos" }),
      ).not.toBeNull();
      expect(toolbar.scrollWidth).toBeLessThanOrEqual(toolbar.clientWidth);
    });
    observer.disconnect();
  });

  it("what_download_says_hangs_below_the_bar_without_moving_the_grid", async () => {
    await open(390);
    const before = gridTop();
    await choose(2);

    await userEvent.click(
      await screen.findByRole("button", { name: "Download" }),
    );

    await waitFor(() => {
      expect(
        document.querySelector("[data-download-note]:not(.empty)"),
      ).not.toBeNull();
    });
    expect(gridTop()).toBe(before);
  });

  it("escape_leaves_and_gives_focus_to_select", async () => {
    await open(1280);
    await choose(1);

    await userEvent.keyboard("{Escape}");

    expect(bar()).toBeNull();
    await waitFor(() => {
      expect(document.activeElement).toBe(select());
    });
  });
});
