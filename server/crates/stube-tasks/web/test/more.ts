import { fireEvent, waitFor } from "@testing-library/svelte";
import { expect } from "vitest";

/** What this needs of a rendered page. */
interface View {
  findByRole: (role: string, by: Named) => Promise<HTMLElement>;
  findAllByRole: (role: string) => Promise<HTMLElement[]>;
}
interface Named {
  name: string | RegExp;
}

/** What the list's menu holds. Everything else is a button on the page. */
const IN_MENU = ["Edit list", "Refresh", "Recently deleted", "Connect a phone"];

const enabled = (element: HTMLElement) =>
  waitFor(() => {
    expect(element.hasAttribute("disabled")).toBe(false);
  });

/** Chooses something on the page or in the list's menu, as a person would. */
export async function press(view: View, name: string | RegExp) {
  const inMenu = typeof name === "string" && IN_MENU.includes(name);
  if (inMenu)
    await fireEvent.click(
      await view.findByRole("button", { name: "More actions" }),
    );
  const box = typeof name === "string" && name.startsWith("Complete ");
  const found = await view.findByRole(
    inMenu ? "menuitem" : box ? "checkbox" : "button",
    { name },
  );
  await enabled(found);
  await fireEvent.click(found);
}

/** The names that the list's menu offers. The menu is closed again. */
export async function offered(view: View) {
  const more = await view.findByRole("button", { name: "More actions" });
  await fireEvent.click(more);
  const names = (await view.findAllByRole("menuitem")).map((item) =>
    item.textContent.trim(),
  );
  await fireEvent.click(more);
  return names;
}

/** The line under a weekly task, whose date is marked up on its own. */
export const meta = (text: string) => (_: string, element: Element | null) =>
  element?.tagName === "SMALL" &&
  element.textContent.replace(/\s+/g, " ").trim() === text;
