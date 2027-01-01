import { waitFor } from "@testing-library/svelte";
import { expect } from "vitest";
import { userEvent } from "vitest/browser";

const viewer = () =>
  document.querySelector<HTMLElement>("dialog.fullscreen[open]");

/** "Remove from album" in the viewer; on a phone it is behind "More". */
export async function removeInViewer(): Promise<void> {
  const more = () =>
    viewer()?.querySelector<HTMLElement>(
      ".viewer-actions button[aria-label='More']",
    );
  const shown = () =>
    [
      ...(viewer()?.querySelectorAll<HTMLElement>(".viewer-actions button") ??
        []),
    ].find(
      (one) =>
        one.textContent.trim() === "Remove from album" && one.checkVisibility(),
    );
  await waitFor(() => {
    expect([more()?.checkVisibility(), shown() !== undefined]).toContain(true);
  });
  const opener = more();
  if (opener?.checkVisibility()) await userEvent.click(opener);
  const action = shown();
  if (!action) throw new Error("no Remove from album in the viewer");
  await userEvent.click(action);
}
