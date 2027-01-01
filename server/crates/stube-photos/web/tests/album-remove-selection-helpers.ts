import { fireEvent, screen, within } from "@testing-library/svelte";
import { grid, label } from "./album-remove-helpers.ts";

export const options = () => screen.getAllByRole("option");
export const tile = (n: number): HTMLElement => {
  const found = options().find(
    (option) => option.getAttribute("aria-label") === label(n),
  );
  if (!found) throw new Error(`no photo ${String(n)}`);
  return found;
};
export const select = () => screen.getByRole("button", { name: "Select" });
export const removeSelected = () =>
  within(screen.getByRole("toolbar", { name: "Selection" })).getByRole(
    "button",
    {
      name: "Remove from album",
    },
  );
export const heading = () => screen.getByRole("heading", { level: 1 });
export const said = (status: { stop: () => string[] }): string[] =>
  status.stop().filter((text) => text !== "");

/** Selection mode on, with the photos `numbers` picked by clicking them. */
export async function picked(...numbers: number[]): Promise<HTMLElement> {
  const list = await grid();
  await fireEvent.click(select());
  for (const n of numbers) await fireEvent.click(tile(n));
  return list;
}
