import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { albumPath } from "../../src/albums.ts";
import type { PhotosTexts } from "../../src/texts/index.ts";
import { deFormal } from "../../src/texts/de-formal.ts";
import { album, detailOf, json, open, photo } from "../albums-helpers.ts";

const A = album(1).id;
const BEA = "stube:core:account:0190aa00-0000-7000-8000-0000000000a2";
const ANN = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";

afterEach(async () => {
  localStorage.clear();
  await page.viewport(414, 896);
});

interface Given {
  readonly width?: number;
  readonly days?: readonly string[];
  readonly sort?: string;
  readonly account?: string;
  readonly texts?: PhotosTexts;
  readonly audience?: unknown;
}

const TWO_DAYS = ["2026-07-13", "2026-07-13", "2026-07-12"];

async function show({
  width = 1280,
  days = TWO_DAYS,
  sort = "taken_desc",
  account = ANN,
  texts,
  audience = { everyone: false, accounts: [] },
}: Given = {}) {
  document.body.replaceChildren();
  await page.viewport(width, 844);
  open(albumPath(A), {
    session: { kind: "user", role: "member", accountId: account },
    ...(texts ? { texts } : {}),
    detail: () => json(detailOf(1, { sort, audience })),
    assets: () =>
      json({
        items: days.map((day, n) => ({
          ...photo(n + 1),
          taken_local: `${day} 1${String(9 - n)}:00:00.0`,
        })),
        next_cursor: null,
      }),
  });
  await waitFor(() => {
    expect(tiles()).toHaveLength(days.length);
  });
}

const tiles = () => [
  ...document.querySelectorAll<HTMLElement>('[role="option"]'),
];
const headings = () =>
  [...document.querySelectorAll<HTMLElement>('[role="listbox"] h3')].map((h) =>
    h.textContent.trim(),
  );
/** The pill is what one presses; the radio itself is not drawn. */
const choose = (name: string) =>
  page.getByRole("radiogroup").getByText(name, { exact: true }).click();
const choice = (name: string) => page.getByRole("radio", { name, exact: true });
const tops = () =>
  tiles().map((tile) => Math.round(tile.getBoundingClientRect().top));

describe("An album day by day", () => {
  it("shows_all_photos_together_until_someone_chooses_days", async () => {
    await show();

    await expect.element(choice("All")).toBeChecked();
    expect(headings()).toEqual([]);
    expect(new Set(tops()).size).toBe(1);

    await choose("Days");

    expect(headings()).toEqual(["Mon, July 13", "Sun, July 12"]);
    const [first, second, third] = tops();
    expect(first).toBe(second);
    expect(third).toBeGreaterThan(first ?? Infinity);

    await choose("All");

    expect(headings()).toEqual([]);
  });

  it("keeps_the_choice_for_the_person_on_this_device", async () => {
    await show();
    await choose("Days");

    await show();
    await expect.element(choice("Days")).toBeChecked();
    expect(headings()).toHaveLength(2);

    await show({ account: BEA });
    await expect.element(choice("All")).toBeChecked();
    expect(headings()).toEqual([]);
  });

  it.each([
    ["of_one_day", { days: ["2026-07-13", "2026-07-13"] }],
    ["in_the_order_photos_were_added", { sort: "added_desc" }],
  ])("offers_no_days_for_an_album_%s", async (_, given) => {
    localStorage.setItem(`stube.photos.album-days.${ANN}`, "days");
    await show(given);

    expect(choice("Days").query()).toBeNull();
    expect(headings()).toEqual([]);
  });

  it("says_the_year_of_each_day_where_an_album_has_several", async () => {
    await show({ days: ["2027-01-02", "2026-12-31"] });
    await choose("Days");

    expect(headings()).toEqual([
      "Sat, January 2, 2027",
      "Thu, December 31, 2026",
    ]);
  });

  it("lets_the_arrow_keys_go_from_day_to_day", async () => {
    await show();
    await choose("Days");
    const grid = document.querySelector<HTMLElement>('[role="listbox"]');
    grid?.focus();
    await userEvent.keyboard("{ArrowDown}");

    expect(grid?.getAttribute("aria-activedescendant")).toBe(tiles()[2]?.id);
  });

  it("fits_a_small_phone_in_german_beside_the_people_and_select", async () => {
    await show({
      width: 320,
      texts: deFormal,
      audience: { everyone: true, accounts: [] },
    });
    await choose("Tage");

    expect(headings()).toEqual(["Mo., 13. Juli", "So., 12. Juli"]);
    expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(320);
    for (const node of document.querySelectorAll<HTMLElement>(
      'input[type="radio"] + .text, [data-album-people], [role="listbox"] h3',
    ))
      expect(node.getBoundingClientRect().right).toBeLessThanOrEqual(320);
  });
});
