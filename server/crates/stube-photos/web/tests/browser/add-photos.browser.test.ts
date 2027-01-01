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
        json(
          detailOf(2, {
            role: "contributor",
            owner: SAM,
            audience: { everyone: true, accounts: [] },
          }),
        ),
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
    await expect
      .element(
        page.getByText(/^Everyone in the household can see what you add/),
      )
      .toBeInViewport({ ratio: 1 });
    await expect
      .element(page.getByRole("button", { name: "Add", exact: true }))
      .toBeInViewport({ ratio: 1 });
  });

it("reads_the_next_months_while_the_member_scrolls_and_keeps_what_is_chosen", async () => {
  await page.viewport(1280, 800);
  const months = [6, 5, 4, 3].map((month) => ({
    key: `2026-0${String(month)}`,
    count: 60,
    etag: `"${String(month)}"`,
  }));
  const read: string[] = [];
  let failing = true;
  open(albumPath(album(2).id), {
    detail: () =>
      json(
        detailOf(2, {
          role: "contributor",
          owner: SAM,
          audience: { everyone: true, accounts: [] },
        }),
      ),
    timeline: (url) => {
      if (url.pathname.endsWith("/buckets")) return json({ buckets: months });
      const key = url.pathname.slice(-7);
      read.push(key);
      if (key === "2026-04" && failing)
        return new Response("{}", { status: 500 });
      const from = months.findIndex((month) => month.key === key) * 60;
      return json({
        items: Array.from({ length: 60 }, (_, at) => photo(from + at + 1)),
      });
    },
  });
  await page.getByRole("button", { name: "Add photos" }).click();
  const grid = page.getByRole("listbox", { name: "Your photos" });
  await grid.getByRole("option").first().click();
  await new Promise((resolve) => setTimeout(resolve, 150));
  expect(read).toEqual(["2026-06"]);

  await userEvent.keyboard("{End}");
  await expect.poll(() => read.length).toBe(2);
  await expect.poll(() => grid.getByRole("option").elements().length).toBe(120);
  // The region is there before the failure, or a screen reader would not say what comes into it.
  const region = document.querySelector('[data-more] [role="status"]');
  if (!region) throw new Error("nothing says a failure");
  const said: string[] = [];
  const watch = new MutationObserver(() => said.push(region.textContent));
  watch.observe(region, {
    childList: true,
    characterData: true,
    subtree: true,
  });
  await userEvent.keyboard("{End}");
  const reason = "More photos could not be loaded.";
  await expect
    .element(page.getByRole("button", { name: "Try again" }))
    .toBeVisible();
  await expect.element(page.getByText(reason).last()).toBeVisible();
  expect(said).toEqual([reason]);
  await page.getByRole("button", { name: "Try again" }).click();
  await expect.poll(() => said).toEqual([reason, "", reason]);
  watch.disconnect();
  failing = false;
  await page.getByRole("button", { name: "Try again" }).click();
  await expect.poll(() => grid.getByRole("option").elements().length).toBe(180);
  await expect.element(grid).toHaveFocus();
  await userEvent.keyboard("{End}");

  await expect.poll(() => grid.getByRole("option").elements().length).toBe(240);
  await expect.element(page.getByText("1 selected")).toBeVisible();
});
