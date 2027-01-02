import { page } from "vitest/browser";

/** The name of the button that holds what is done less often with an album; focus returns to it. */
export const MORE = "More album actions";

export const moreButton = () => page.getByRole("button", { name: MORE });

/** Opens the album's editor. */
export async function pressEdit(): Promise<void> {
  await moreButton().click();
  await page.getByRole("menuitem", { name: "Edit album" }).click();
}

/** What leads back to the albums: the sidebar where there is one, else the page itself. */
export const back = (width: number) =>
  page.getByRole("button", {
    name: width > 720 ? "All albums" : "Back to Albums",
    exact: true,
  });

/** What has the focus once back: the sidebar keeps it, the page hands it to what it leads to. */
export const focusedAfterBack = (width: number, there: Element | null) =>
  width > 720 ? back(width).element() : there;
