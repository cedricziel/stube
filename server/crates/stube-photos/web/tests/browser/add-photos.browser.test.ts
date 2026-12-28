import { page, userEvent } from "vitest/browser";
import { expect, it } from "vitest";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { albumPath } from "../../src/albums.ts";
import { album, detailOf, json, open, photo } from "../albums-helpers.ts";

const SAM = "stube:core:account:0190aa00-0000-7000-8000-0000000000a1";

for (const [width, height] of [
  [1280, 800],
  [375, 640],
] as const)
  it(`who_sees_the_photos_and_add_stay_on_screen_however_far_the_member_scrolls_${String(width)}`, async () => {
    await page.viewport(width, height);
    open(albumPath(album(2).id), {
      detail: () =>
        json(detailOf(2, { role: "contributor", owner: SAM, audience: { everyone: true, accounts: [] } })),
      timeline: (url) =>
        url.pathname.endsWith("/buckets")
          ? json({ buckets: [{ key: "2026-07", count: 90, etag: '"a"' }] })
          : json({ items: Array.from({ length: 90 }, (_, i) => photo(i + 1)) }),
    });
    await page.getByRole("button", { name: "Add photos" }).click();
    const grid = page.getByRole("listbox", { name: "Your photos" });
    await page.getByRole("option").first().click();

    await expect.element(grid).toHaveFocus();
    await userEvent.keyboard("{End}");

    await expect.element(page.getByRole("option").last()).toBeInViewport();
    await expect.element(page.getByText(/^Everyone in the household can see what you add/)).toBeInViewport({ ratio: 1 });
    await expect.element(page.getByRole("button", { name: "Add", exact: true })).toBeInViewport({ ratio: 1 });
  });
