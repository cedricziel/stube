import { screen, within } from "@testing-library/svelte";

/** The viewer's own status region: the page keeps another outside the dialog. */
export const viewerStatus = (): HTMLElement =>
  within(screen.getByRole("dialog")).getByRole("status");

/** What the viewer says, or nothing while there is no viewer. */
export const viewerStatusText = (): string => {
  const dialog = screen.queryByRole("dialog");
  return (dialog && within(dialog).queryByRole("status")?.textContent) ?? "";
};

/** The page's status region, which says what a change did once the viewer has closed. */
export const pageStatus = (): HTMLElement => {
  const regions = screen
    .getAllByRole("status")
    .filter((region) => region.closest("dialog") === null);
  const [only] = regions;
  if (regions.length !== 1 || !only) throw new Error("expected one page status region");
  return only;
};
