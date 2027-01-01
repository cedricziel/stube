import { cleanup, fireEvent, waitFor } from "@testing-library/svelte";
import { afterEach, beforeEach, expect, test } from "vitest";
import { page, userEvent } from "vitest/browser";
import { pressAndHold } from "../../../../../web/packages/ui/test/browser/touch.ts";
import {
  ada,
  Fake,
  own,
  person,
  problem,
  route,
  show,
  shop,
  sound,
} from "./fake.ts";

beforeEach(async () => {
  await page.viewport(1000, 740);
});
afterEach(async () => {
  cleanup();
  document.body.replaceChildren();
  await page.viewport(360, 740);
});

async function start(width = 360) {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  fake.put("zoe.vcf", person({ name: "Zoe Example" }), own);
  const shown = show(fake, width);
  const adaRow = await shown.view.findByRole("option", { name: /Ada/ });
  return { fake, adaRow, ...shown };
}
type Shown = Awaited<ReturnType<typeof start>>;
const menu = () =>
  document.querySelector<HTMLElement>("[role=menu]:popover-open");
const offered = () =>
  [...(menu()?.querySelectorAll("[role=menuitem]") ?? [])].map((item) =>
    item.textContent.replace(/\s+/g, " ").trim(),
  );
async function choose(name: string) {
  const found = [
    ...(menu()?.querySelectorAll<HTMLElement>("[role=menuitem]") ?? []),
  ].find((item) => item.textContent.trim().startsWith(name));
  if (!found) throw new Error(`${name} is not offered`);
  await userEvent.click(found);
}
const rightClick = (element: Element) =>
  userEvent.click(element, { button: "right" });
const list = ({ view }: Shown) =>
  view.getByRole("listbox", { name: "Contacts" });
const ALL = ["Open Enter", "Edit", "Move to Private", "Delete"];

test("a right click opens the actions of a person and not the person", async () => {
  const shown = await start();
  await rightClick(shown.adaRow);
  expect(menu()?.getAttribute("aria-label")).toBe(
    "Actions for Dr. Ada Example",
  );
  expect(offered()).toEqual(ALL);
  expect(shown.fake.ctx.route.path).toBe("/");
  await sound(shown.container);
  await userEvent.keyboard("{Escape}");
  expect(menu()).toBeNull();
  expect(document.activeElement).toBe(list(shown));
});

test("the page of a person offers the same actions", async () => {
  const { view, press, choose: open } = await start();
  await open(/Ada/);
  for (const name of ["Edit", "Move to Private", "Actions for Dr. Ada Example"])
    expect(await view.findByRole("button", { name })).toBeTruthy();
  await press("Move to Private");
  expect(view.getByRole("dialog").textContent).toMatch(
    /Move “Dr. Ada Example”/,
  );
});

test("the menu key opens the actions of the active person", async () => {
  const shown = await start();
  list(shown).focus();
  await userEvent.keyboard("{Shift>}{F10}{/Shift}");
  expect(offered()).toEqual(ALL);
});

test("press and hold opens the actions", async () => {
  const { adaRow, fake } = await start();
  await pressAndHold(adaRow);
  expect(offered()).toEqual(ALL);
  expect(fake.ctx.route.path).toBe("/");
});

test("deletes another person than the open one, which stays open", async () => {
  const { fake, adaRow, view, press, choose: open } = await start(1000);
  await open(/Corner shop/);
  await view.findByText("+1 202 555 0110", { selector: "a bdi" });
  await rightClick(adaRow);
  await choose("Delete");
  await press("Delete contact");
  await waitFor(() => {
    expect(view.queryByRole("option", { name: /Ada/ })).toBeNull();
  });
  expect(fake.ctx.route.path).toBe(route("shop.vcf"));
  expect(fake.ctx.calls.toast[0]?.message).toBe("Contact deleted");
});

test("moves another person than the open one, which stays open", async () => {
  const { fake, adaRow, view, choose: open } = await start(1000);
  await open(/Corner shop/);
  await rightClick(adaRow);
  await choose("Move to Private");
  const dialog = await view.findByRole("dialog");
  const yes = [...dialog.querySelectorAll("button")].find(
    (button) => button.textContent.trim() === "Move to Private",
  );
  if (yes) await fireEvent.click(yes);
  await waitFor(() => {
    expect(fake.cards.get("moved.vcf")?.book).toBe(own);
    expect(view.queryByRole("dialog")).toBeNull();
  });
  expect(fake.ctx.route.path).toBe(route("shop.vcf"));
});

test("edits from the list and comes back to it", async () => {
  const shown = await start();
  await rightClick(shown.adaRow);
  await choose("Edit");
  await waitFor(() => {
    expect(shown.fake.ctx.route.path).toBe(route("ada.vcf", "/edit"));
  });
  await shown.press("Cancel");
  await waitFor(() => {
    expect(shown.fake.ctx.route.path).toBe("/");
    expect(document.activeElement).toBe(list(shown));
  });
});

test("says so when the person is gone or access ended", async () => {
  const { fake, adaRow, view } = await start();
  await rightClick(adaRow);
  fake.next.push(() => problem(404));
  await choose("Edit");
  await view.findByText("This contact is not in the address book any more.");
  await rightClick(await view.findByRole("option", { name: /Ada/ }));
  fake.next.push(() => problem(403, "Access revoked"));
  await choose("Delete");
  await view.findByText("Access revoked");
  expect(view.queryByRole("option")).toBeNull();
});

test("an address book is hidden and shown from its menu", async () => {
  const { view, container } = await start();
  await rightClick(view.getByRole("checkbox", { name: "Private" }));
  expect(menu()?.getAttribute("aria-label")).toBe("Actions for Private");
  expect(offered()).toEqual([
    "Hide",
    "Recently deleted",
    "Save Private as a file",
  ]);
  await choose("Hide");
  await waitFor(() => {
    expect(view.queryByRole("option", { name: /Zoe/ })).toBeNull();
  });
  await rightClick(view.getByRole("checkbox", { name: "Private" }));
  expect(offered()[0]).toBe("Show");
  await sound(container);
});
