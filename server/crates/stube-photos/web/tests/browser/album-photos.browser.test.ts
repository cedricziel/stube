import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import { createTestContext } from "@stube/sdk/testing";
import { mount } from "../../src/index.ts";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";

const gid = (n: number) =>
  `stube:photos:album:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;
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
  new Response(JSON.stringify(body), {
    headers: { "content-type": "application/json", etag: '"x"' },
  });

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
async function openAlbum(
  width: number,
  first: number,
  second: number,
  gate?: Promise<void>,
) {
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
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(json({ buckets: [] }));
    if (url.pathname.endsWith("/assets")) {
      reads.push(url.search);
      if (url.searchParams.get("cursor") === "next") {
        const answer = () =>
          json({
            items: Array.from({ length: second }, (_, i) =>
              photo(first + i + 1),
            ),
            next_cursor: null,
          });
        return gate ? gate.then(answer) : Promise.resolve(answer());
      }
      return Promise.resolve(
        json({
          items: Array.from({ length: first }, (_, i) => photo(i + 1)),
          next_cursor: second > 0 ? "next" : null,
        }),
      );
    }
    if (/\/albums\/[^/]+$/.test(url.pathname))
      return Promise.resolve(
        json({
          id: gid(1),
          title: "Summer",
          description: "",
          cover: null,
          sort: "taken_desc",
          revision: 1,
          role: "owner",
          updated_at: "2026-07-12T10:00:00Z",
        }),
      );
    return Promise.resolve(json({}));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  return { ctx, reads };
}

const tiles = () => [
  ...document.querySelectorAll<HTMLElement>('[role="listbox"] [role="option"]'),
];
const end = () => document.querySelector<HTMLElement>("[data-more]");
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
    expect(end()).toBeNull();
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

    expect(list?.getAttribute("aria-activedescendant")).toBe(
      tiles()[columns]?.id,
    );
  });
});

/** An album of `total` photos as the server pages it: 50 at first, then as many as asked for. */
async function openLong(
  total: number,
  fail: (read: number) => boolean = () => false,
) {
  await page.viewport(1280, 844);
  // As the shell does: the window has a height, and the album scrolls in it.
  const frame = document.createElement("div");
  frame.style.height = "100vh";
  const element = document.createElement("div");
  frame.append(element);
  document.body.append(frame);
  const ctx = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: `/albums/${encodeURIComponent(gid(1))}`,
  });
  const reads: string[] = [];
  ctx.api.fetch = (target) => {
    const url = new URL(target, location.origin);
    if (url.pathname === "/api/photos/v1/timeline/buckets")
      return Promise.resolve(json({ buckets: [] }));
    if (url.pathname.endsWith("/assets")) {
      reads.push(url.search);
      if (fail(reads.length))
        return Promise.resolve(
          new Response(
            JSON.stringify({
              type: "urn:stube:problem:internal",
              title: "Photos are down",
              status: 500,
            }),
            {
              status: 500,
              headers: { "content-type": "application/problem+json" },
            },
          ),
        );
      const from = Number(url.searchParams.get("cursor") ?? 0);
      const to = Math.min(
        total,
        from + Number(url.searchParams.get("limit") ?? 50),
      );
      return Promise.resolve(
        json({
          items: Array.from({ length: to - from }, (_, at) =>
            photo(from + at + 1),
          ),
          next_cursor: to < total ? String(to) : null,
          totals:
            from === 0
              ? { photos: total, videos: 0, new: 0, never_opened: false }
              : null,
        }),
      );
    }
    if (/\/albums\/[^/]+$/.test(url.pathname))
      return Promise.resolve(
        json({
          id: gid(1),
          title: "Summer",
          description: "",
          cover: null,
          sort: "taken_desc",
          revision: 1,
          role: "owner",
          updated_at: "2026-07-12T10:00:00Z",
        }),
      );
    return Promise.resolve(json({}));
  };
  const handle = mount(element, ctx);
  mounted.push(() => void handle.unmount());
  await waitFor(() => {
    expect(tiles().length).toBeGreaterThanOrEqual(50);
  });
  const scroller = document.querySelector<HTMLElement>("[data-album-detail]");
  if (!scroller) throw new Error("no album");
  return { reads, scroller };
}
const settle = () => new Promise((resolve) => setTimeout(resolve, 150));
const inOrder = (count: number) =>
  Array.from({ length: count }, (_, at) => photo(at + 1).id.slice(-12));
const listed = () => tiles().map((tile) => tile.id.slice(-12));

describe("A long album", () => {
  it("scrolls_from_the_first_photo_to_the_last_without_a_button_and_shows_each_once", async () => {
    const { reads, scroller } = await openLong(620);
    await settle();
    // Nothing is asked for while the end is more than a screen away.
    expect(reads).toHaveLength(1);

    while (listed().length < 620) {
      const before = tiles().length;
      const height = scroller.scrollHeight;
      scroller.scrollTop = height;
      await waitFor(() => {
        expect(tiles().length).toBeGreaterThan(before);
      });
      expect(scroller.scrollHeight).toBeGreaterThan(height);
    }

    expect(listed()).toEqual(inOrder(620));
    expect(reads).toHaveLength(4);
    await waitFor(() => {
      expect(end()).toBeNull();
    });
  });

  it("keeps_what_is_on_screen_where_it_is_while_photos_arrive", async () => {
    const { scroller } = await openLong(300);
    await settle();
    const at = tiles()[24];
    if (!at) throw new Error("no tile");
    at.scrollIntoView({ block: "start" });
    const top = at.getBoundingClientRect().top;
    scroller.dispatchEvent(new Event("scroll"));
    await waitFor(() => {
      expect(tiles().length).toBeGreaterThan(50);
    });
    await settle();

    expect(Math.abs(at.getBoundingClientRect().top - top)).toBeLessThan(1);
  });

  it("goes_through_the_whole_album_by_keyboard", async () => {
    await openLong(620);
    const list = document.querySelector<HTMLElement>('[role="listbox"]');
    list?.focus();
    for (
      let turn = 0;
      turn < 8 &&
      list?.getAttribute("aria-activedescendant") !==
        `asset-${photo(620).id.split(":").at(-1) ?? ""}`;
      turn += 1
    ) {
      await userEvent.keyboard("{End}");
      await settle();
    }

    expect(list?.getAttribute("aria-activedescendant")).toBe(tiles()[619]?.id);
    expect(document.activeElement).toBe(list);
  });

  it("a_failed_page_keeps_the_photos_and_the_place_and_offers_a_retry", async () => {
    const { reads, scroller } = await openLong(300, (read) => read === 2);
    scroller.scrollTop = scroller.scrollHeight;
    const again = page.getByRole("button", { name: "Try again" });
    await expect.element(again).toBeVisible();
    await settle();
    expect(reads).toHaveLength(2);
    expect(tiles()).toHaveLength(50);
    expect(end()?.textContent).toContain("Photos are down");

    const button =
      document.querySelector<HTMLButtonElement>("[data-more] button");
    button?.focus();
    await userEvent.keyboard("{Enter}");

    await waitFor(() => {
      expect(tiles().length).toBeGreaterThan(50);
    });
    await settle();
    const list = document.querySelector<HTMLElement>('[role="listbox"]');
    expect(document.activeElement).toBe(list);
    expect(list?.getAttribute("aria-activedescendant")).toBe(tiles()[50]?.id);
    const box = tiles()[50]?.getBoundingClientRect();
    expect(box && box.top >= 0 && box.bottom <= 844).toBe(true);
  });

  it("the_viewer_walks_past_the_loaded_photos_and_closes_at_the_photo_it_reached", async () => {
    const { scroller } = await openLong(300);
    await settle();
    const fourth = tiles()[3];
    if (!fourth) throw new Error("no tile");
    await userEvent.click(fourth);
    await waitFor(() => {
      expect(document.querySelector("dialog[open]")).not.toBeNull();
    });
    for (let step = 0; step < 60; step += 1)
      await userEvent.keyboard("{ArrowRight}");
    await userEvent.keyboard("{Escape}");
    await waitFor(() => {
      expect(document.querySelector("dialog[open]")).toBeNull();
    });
    await settle();

    const reached = tiles()[63];
    expect(
      document
        .querySelector('[role="listbox"]')
        ?.getAttribute("aria-activedescendant"),
    ).toBe(reached?.id);
    const box = reached?.getBoundingClientRect();
    expect(box && box.top >= 0 && box.bottom <= 844).toBe(true);
    expect(scroller.scrollTop).toBeGreaterThan(0);
  });
});
