import { afterEach, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { largeText } from "../../../../../../web/packages/ui/test/large-text.ts";
import { albumPath } from "../../src/albums.ts";
import type { PhotosTexts } from "../../src/texts/index.ts";
import { deFormal } from "../../src/texts/de-formal.ts";
import { album, detailOf, json, open, photo } from "../albums-helpers.ts";

const A = album(1).id;

afterEach(async () => {
  await page.viewport(414, 896);
});

const one = (selector: string): HTMLElement => {
  const found = document.querySelector<HTMLElement>(selector);
  if (!found) throw new Error(`no ${selector}`);
  return found;
};
const box = (selector: string): DOMRect =>
  one(selector).getBoundingClientRect();

async function show(
  width: number,
  detail: Record<string, unknown> = {},
  titles: readonly string[] = ["Album 1"],
  texts?: PhotosTexts,
) {
  await page.viewport(width, 844);
  const opened = open(albumPath(A), {
    ...(texts ? { texts } : {}),
    detail: () =>
      json(
        detailOf(1, { audience: { everyone: false, accounts: [] }, ...detail }),
      ),
    assets: () => json({ items: [photo(1), photo(2)], next_cursor: null }),
    sidebar: (url) =>
      json({
        items:
          url.searchParams.get("filter") === "owned"
            ? titles.map((title, n) => album(n + 1, { title }))
            : [],
        next_cursor: null,
      }),
  });
  await waitFor(() => one('[role="option"]'));
  return opened;
}
it.each([320, 800, 1280])(
  "the_cover_reaches_both_sides_of_the_page_at_%i_px",
  async (width) => {
    await show(width);
    const around = box("[data-album-detail]");
    const cover = box("[data-album-header]");
    expect(cover.left).toBe(around.left);
    expect(cover.width).toBe(one("[data-album-detail]").clientWidth);
    expect(box("[data-album-heading]").left).toBe(box('[role="listbox"]').left);
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(width);
  },
);

/** The buttons above the cover, once all four are there. */
const actions = (): Promise<HTMLElement[]> =>
  waitFor(() => {
    const found = [
      ...document.querySelectorAll<HTMLElement>("[data-album-actions] button"),
    ].filter((button) => button.checkVisibility());
    expect(found).toHaveLength(4);
    return found;
  });

it("a_phone_has_its_actions_on_one_line_in_german_too", async () => {
  await show(320, {}, ["Album 1"], deFormal);
  const buttons = await actions();
  await document.fonts.ready;

  expect(buttons.map((button) => button.textContent.trim())).toEqual([
    "",
    "Hinzufügen",
    "Teilen",
    "",
  ]);
  expect(buttons.map((button) => button.ariaLabel)).toEqual([
    "Zurück zu den Alben",
    "Fotos hinzufügen",
    "Album teilen",
    "Weitere Aktionen für das Album",
  ]);
  const tops = buttons.map((button) =>
    Math.round(button.getBoundingClientRect().top),
  );
  expect(new Set(tops).size).toBe(1);
});

it("actions_that_need_two_lines_stay_above_the_cover", async () => {
  largeText();
  try {
    await show(320, {}, ["Album 1"], deFormal);
    // As in a window, which is not as tall as the album.
    const detail = one("[data-album-detail]");
    detail.style.flex = "none";
    detail.style.height = "300px";
    const buttons = await actions();
    const cover = box("[data-album-header]");
    for (const button of buttons)
      expect(button.getBoundingClientRect().bottom).toBeLessThanOrEqual(
        cover.top,
      );
  } finally {
    document.documentElement.removeAttribute("style");
  }
});

it("the_people_of_a_shared_album_and_select_share_a_line_on_a_phone", async () => {
  await show(320, { audience: { everyone: true, accounts: [] } });
  const people = await waitFor(() => one("[data-album-people]"));
  const select = page
    .getByRole("button", { name: "Select", exact: true })
    .element()
    .getBoundingClientRect();
  const row = people.getBoundingClientRect();
  const grid = box('[role="listbox"]');

  expect(row.top + row.height / 2).toBeCloseTo(
    select.top + select.height / 2,
    0,
  );
  expect(row.left).toBe(grid.left);
  expect(Math.round(select.right)).toBe(Math.round(grid.right));
  expect(row.top).toBeGreaterThanOrEqual(box("[data-album-header]").bottom);
});

it("select_stands_at_the_end_of_the_line_under_the_cover", async () => {
  await show(1280);
  const select = page
    .getByRole("button", { name: "Select", exact: true })
    .element()
    .getBoundingClientRect();
  const grid = box('[role="listbox"]');
  expect(Math.round(select.right)).toBe(Math.round(grid.right));
  expect(select.top).toBeGreaterThanOrEqual(box("[data-album-header]").bottom);
});

it("a_long_name_in_the_sidebar_takes_two_lines", async () => {
  await show(1280, {}, ["Wanderungen in den Alpen", "Oma"]);
  const rows = await waitFor(() => {
    const found = [
      ...document.querySelectorAll<HTMLElement>("[data-album-row] .name"),
    ];
    expect(found).toHaveLength(2);
    return found;
  });
  const [long, short] = rows;
  if (!long || !short) throw new Error("no rows");
  expect(long.offsetHeight).toBe(2 * short.offsetHeight);
  expect(long.scrollHeight).toBeLessThanOrEqual(long.clientHeight);
  const row = long.closest("button");
  expect(row?.scrollHeight).toBeLessThanOrEqual(row?.clientHeight ?? 0);
});

it.each([320, 1280])(
  "a_late_count_moves_nothing_under_an_album_without_a_cover_at_%i_px",
  async (width) => {
    await page.viewport(width, 844);
    let arrive: () => void = () => undefined;
    const held = new Promise<void>((done) => (arrive = done));
    open(albumPath(A), {
      detail: () => json(detailOf(1, { cover: null })),
      assets: () =>
        held.then(() =>
          json({ items: [photo(1), photo(2)], next_cursor: null }),
        ),
    });
    await waitFor(() => one("[data-album-header]"));
    await document.fonts.ready;
    const before = box("[data-album-header]").bottom;

    arrive();
    await waitFor(() => {
      expect(one("[data-album-contents]").textContent).toMatch(/2\sphotos/);
    });

    expect(box("[data-album-header]").bottom).toBe(before);
  },
);

it("an_album_known_to_be_empty_keeps_no_room_for_a_count", async () => {
  await page.viewport(320, 844);
  open(albumPath(A), {
    detail: () => json(detailOf(1, { cover: null })),
    assets: () => json({ items: [], next_cursor: null }),
  });

  await waitFor(() => {
    expect(box("[data-album-header]").height).toBeLessThan(100);
  });
});
