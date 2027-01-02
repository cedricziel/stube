import { fireEvent, waitFor } from "@testing-library/svelte";

const button = () =>
  document.querySelector<HTMLElement>(
    "[data-album-actions] [aria-haspopup=menu]",
  );

/** The button that opens the menu of the open album. */
export function moreActions(): HTMLElement {
  const found = button();
  if (!found) throw new Error("the album has no menu");
  return found;
}

/** What that menu offers; by attribute, as jsdom knows nothing of popovers and keeps it hidden. */
export const albumActions = (): string[] =>
  [...document.querySelectorAll("[data-album-actions] [role=menuitem]")].map(
    (item) => item.textContent.trim(),
  );

/** Waits until the open album offers `name` in its menu. */
export const offersAction = (name: string): Promise<void> =>
  waitFor(() => {
    if (!albumActions().includes(name))
      throw new Error(`the album does not offer ${name}`);
  });

/** Chooses `name` from the menu of the open album. */
export async function chooseAction(name: string): Promise<void> {
  await offersAction(name);
  moreActions().focus();
  await fireEvent.click(moreActions());
  const item = [
    ...document.querySelectorAll("[data-album-actions] [role=menuitem]"),
  ].find((each) => each.textContent.trim() === name);
  if (item) await fireEvent.click(item);
}
