import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const gid = (n: number) => `stube:photos:album:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
const photo = (n: number) => ({
  id: `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`,
  taken_local: "2026-07-12 10:00:00.0",
  w: 320,
  h: 240,
  kind: "photo",
  favourite: false,
  archived: false,
  has_motion: false,
  thumbhash: null,
  thumb_v: "1",
});
const json = (body: unknown) =>
  new Response(JSON.stringify(body), { headers: { "content-type": "application/json", etag: '"x"' } });

const mounted: (() => void)[] = [];
afterEach(async () => {
  for (const cleanup of mounted.splice(0)) cleanup();
  document.body.replaceChildren();
  await page.viewport(414, 896);
});

/**
 * Opens album 1 at this width. The first page holds `first` photos with a next page of `second`
 * after it; `gate` holds that second page until it settles.
 */
async function openAlbum(width: number, first: number, second: number, gate?: Promise<void>) {
  await page.viewport(width, 844);
  const element = document.createElement("div");
  element.style.height = "100vh";
  document.body.append(element);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: `/albums/${encodeURIComponent(gid(1))}`,
  });
  const reads: string[] = [];
  ctx.api.fetch = (target) => {
    const url = new URL(target, location.origin);
    if (url.pathname === "/api/photos/v1/timeline/buckets") return Promise.resolve(json({ buckets: [] }));
    if (url.pathname.endsWith("/assets")) {
      reads.push(url.search);
      if (url.searchParams.get("cursor") === "next") {
        const answer = () => json({ items: Array.from({ length: second }, (_, i) => photo(first + i + 1)), next_cursor: null });
        return gate ? gate.then(answer) : Promise.resolve(answer());
      }
      return Promise.resolve(json({ items: Array.from({ length: first }, (_, i) => photo(i + 1)), next_cursor: second > 0 ? "next" : null }));
    }
    if (/\/albums\/[^/]+$/.test(url.pathname))
      return Promise.resolve(
        json({ id: gid(1), title: "Summer", description: "", cover: null, sort: "taken_desc", revision: 1, role: "owner", updated_at: "2026-07-12T10:00:00Z" }),
      );
    return Promise.resolve(json({}));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return { ctx, reads };
}

const tiles = () => [...document.querySelectorAll<HTMLElement>('[role="listbox"] [role="option"]')];
const showMore = () => [...document.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent.trim() === "Show more photos");
const status = () =>
  [...document.querySelectorAll('[role="status"]')].find((node) => node.closest("dialog") === null)?.textContent;
const columnsInFirstRow = () => {
  const [first] = tiles();
  return tiles().filter((tile) => tile.style.top === first?.style.top).length;
};

describe.each([
  ["desktop", 1280, (columns: number) => columns >= 5],
  ["phone", 414, (columns: number) => columns === 3],
])("Album photos at %s width", (_, width, columnsFit) => {
  it("the_grid_uses_the_timeline_geometry_for_its_width", async () => {
    await openAlbum(width, 12, 0);
    await waitFor(() => {
      expect(tiles()).toHaveLength(12);
    });

    expect(columnsFit(columnsInFirstRow())).toBe(true);
    expect(showMore()).toBeUndefined();
  });

  it("the_final_show_more_hands_focus_to_the_title_and_says_so", async () => {
    await openAlbum(width, 4, 3);
    await waitFor(() => {
      expect(showMore()).not.toBeUndefined();
    });
    showMore()?.focus();

    await userEvent.keyboard("{Enter}");

    await waitFor(() => {
      expect(tiles()).toHaveLength(7);
    });
    expect(showMore()).toBeUndefined();
    await waitFor(() => {
      expect(document.activeElement).toBe(document.querySelector("h1"));
    });
    expect(status()).toBe("All photos shown");
  });

  it("a_show_more_that_ends_after_focus_moved_away_neither_moves_focus_nor_speaks", async () => {
    let release!: () => void;
    const gate = new Promise<void>((resolve) => (release = resolve));
    await openAlbum(width, 4, 3, gate);
    await waitFor(() => {
      expect(showMore()).not.toBeUndefined();
    });
    showMore()?.focus();
    await userEvent.keyboard("{Enter}");
    const list = document.querySelector<HTMLElement>('[role="listbox"]');
    list?.focus();
    expect(document.activeElement).toBe(list);

    release();
    await waitFor(() => {
      expect(tiles()).toHaveLength(7);
    });
    await new Promise((resolve) => setTimeout(resolve, 60));

    expect(document.activeElement).toBe(list);
    expect(status() ?? "").not.toContain("All photos shown");
  });

  it("arrows_move_the_active_photo_a_row_at_a_time", async () => {
    await openAlbum(width, 12, 0);
    await waitFor(() => {
      expect(tiles()).toHaveLength(12);
    });
    const columns = columnsInFirstRow();
    const list = document.querySelector<HTMLElement>('[role="listbox"]');
    list?.focus();

    await userEvent.keyboard("{ArrowDown}");

    expect(list?.getAttribute("aria-activedescendant")).toBe(tiles()[columns]?.id);
  });
});
