import { page } from "vitest/browser";

/** The button that leads to "Edit album": itself where there is room, else the album's menu. */
export const editButton = () =>
  page.getByRole("button", { name: /^(Edit album|More album actions)$/ });

/** Opens the album's editor the way a member does at this width. */
export async function pressEdit(): Promise<void> {
  const fromMenu =
    editButton().element().getAttribute("aria-haspopup") === "menu";
  await editButton().click();
  if (fromMenu)
    await page.getByRole("menuitem", { name: "Edit album" }).click();
}

/** Where focus returns once the editor closes. */
export const editOpener = (width: number) =>
  width < 496 ? "More album actions" : "Edit album";
