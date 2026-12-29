import { afterEach, describe, expect, it } from "vitest";
import { waitFor } from "@testing-library/svelte";
import { page, userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { albumPath } from "../../src/albums.ts";
import { album, detailOf, json, open, photo } from "../albums-helpers.ts";

const A = album(1).id;
const share = {
  id: "stube:core:share:00000000-0000-7000-8000-000000000001",
  object: { id: A },
  subject: "stube:core:account:00000000-0000-7000-8000-000000000001",
};

afterEach(async () => {
  await page.viewport(414, 896);
});

async function show(width: number, role: "owner" | "viewer") {
  await page.viewport(width, 844);
  open(albumPath(A), {
    detail: () => json(detailOf(1, { role, audience: { everyone: false, accounts: [] } })),
    assets: () => json({ items: [photo(1)], next_cursor: null }),
    // How a shared album reaches the member, which leaving asks first.
    other: (url) =>
      url.pathname === "/api/v1/shares" ? json({ items: [share], next_cursor: null }) : undefined,
  });
  await waitFor(() => {
    expect(document.querySelector('[role="option"]')).not.toBeNull();
  });
}

const head = () => document.querySelector<HTMLElement>("[data-album-actions]");
/** The words of the buttons one can see above the album, in order. */
const buttons = () =>
  [...(head()?.querySelectorAll<HTMLElement>("button") ?? [])]
    .filter((b) => b.checkVisibility())
    .map((b) => b.getAttribute("aria-label") ?? b.textContent.trim());
const rows = () =>
  new Set(
    [...(head()?.querySelectorAll<HTMLElement>("button") ?? [])]
      .filter((b) => b.checkVisibility())
      .map((b) => Math.round(b.getBoundingClientRect().top)),
  ).size;
const menu = async () => {
  await userEvent.click(page.getByRole("button", { name: "More album actions" }));
  await waitFor(() => {
    expect(document.querySelector('[role="menuitem"]')).not.toBeNull();
  });
  return [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')]
    .filter((item) => item.checkVisibility())
    .map((item) => item.textContent.trim());
};

describe("An album's actions on a phone", () => {
  it("are_one_row_of_back_add_share_and_more", async () => {
    await show(390, "owner");

    await waitFor(() => {
      expect(buttons()).toEqual(["Back to Albums", "Add photos", "Share", "More album actions"]);
    });
    expect(rows()).toBe(1);
    expect(await menu()).toEqual(["Edit album", "Download album"]);
    await userEvent.click(page.getByRole("menuitem", { name: "Edit album" }));
    await expect.element(page.getByRole("dialog", { name: "Edit album" })).toBeVisible();
  });

  it("put_leaving_and_downloading_behind_more_for_a_viewer", async () => {
    await show(390, "viewer");

    await waitFor(() => {
      expect(buttons()).toEqual(["Back to Albums", "More album actions"]);
    });
    expect(await menu()).toEqual(["Download album", "Leave album"]);
    await userEvent.click(page.getByRole("menuitem", { name: "Leave album" }));
    await expect.element(page.getByRole("dialog", { name: "Leave album" })).toBeVisible();
  });

  it("stay_as_they_were_on_a_desktop", async () => {
    await show(1280, "owner");

    await waitFor(() => {
      expect(buttons()).toEqual(["Back to Albums", "Add photos", "Edit album", "Share", "Download album"]);
    });
  });
});
