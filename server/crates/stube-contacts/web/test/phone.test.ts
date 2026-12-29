import { cleanup } from "@testing-library/svelte";
import { afterEach, expect, test } from "vitest";
import { ada, entry, Fake, own, person, route, shop, show, sound } from "./fake.ts";

afterEach(() => {
  cleanup();
  document.body.replaceChildren();
  document.documentElement.removeAttribute("style");
});

/** Doubles the text, as the text size of a phone does in its web view. */
function largeText() {
  const root = document.documentElement;
  for (const name of ["title", "body", "label", "meta", "display", "heading"]) {
    const font = getComputedStyle(root).getPropertyValue(`--type-${name}`);
    root.style.setProperty(
      `--type-${name}`,
      font.replace(/([\d.]+)px/, (_, size) => `${String(2 * Number(size))}px`),
    );
  }
}
const box = (element: Element) => element.getBoundingClientRect();
const people = () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  fake.put("ben.vcf", person({ name: "Ben Sample", phones: [entry("+1 202 555 0120")] }), own);
  return fake;
};
/** The two halves of the birthday that are beside or below each other. */
const apart = (a: DOMRect, b: DOMRect) =>
  a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top;

test("large_text_keeps_the_list_usable", async () => {
  largeText();
  const { container, view } = show(people(), 320);
  const option = await view.findByRole("option", { name: /Ben/ });
  for (const name of ["New contact", "More actions"])
    expect(box(view.getByRole("button", { name })).right).toBeLessThanOrEqual(320);
  // Both lines of a contact are inside its row, and the list shows some of them.
  const [name, about] = [...option.querySelectorAll("bdi")].map(box);
  expect(name?.top).toBeGreaterThanOrEqual(box(option).top);
  expect(about?.bottom).toBeLessThanOrEqual(box(option).bottom);
  expect(box(view.getByRole("listbox")).height).toBeGreaterThanOrEqual(
    2 * box(option).height,
  );
  await sound(container);
});

test("large_text_keeps_the_form_apart", async () => {
  largeText();
  const { container, view, press } = show(new Fake({ "ada.vcf": ada }, route("ada.vcf")), 320);
  await press("Edit");
  const day = box(await view.findByLabelText("Day"));
  const month = box(view.getByRole("combobox", { name: "Month" }));
  const year = box(view.getByLabelText("Year"));
  expect([apart(day, month), apart(month, year), apart(day, year)]).toEqual([true, true, true]);
  await sound(container);
});

test("large_text_leaves_the_import_its_width", async () => {
  largeText();
  const { container, view, menu } = show(people(), 320);
  await view.findByRole("option", { name: /Ben/ });
  await menu("Import contacts");
  const text = (await view.findByText("Private.")).closest("p");
  expect(text && box(text).width).toBeGreaterThanOrEqual(200);
  await sound(container);
});

test("the_line_with_save_leaves_room_above_a_keyboard", async () => {
  const { container, view, press } = show(people(), 320);
  await press("New contact");
  const save = await view.findByRole("button", { name: "Save" });
  const line = save.parentElement;
  expect(line && box(line).height).toBeLessThanOrEqual(64);
  // Who sees the contact stands where the address book is chosen.
  const who = view.getByText(/Only you see this contact in Stube/);
  const first = view.getByLabelText("First name");
  expect(who.compareDocumentPosition(first)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  expect(box(first).bottom - box(container).top).toBeLessThanOrEqual(340);
  await sound(container);
});

test("the_whole_row_of_a_number_calls", async () => {
  const { view } = show(new Fake({ "ada.vcf": ada }, route("ada.vcf")));
  for (const name of ["+1 (202) 555-0100", "ada@example.test"]) {
    const link = await view.findByRole("link", { name });
    const row = link.closest("dl > div");
    if (!row) throw new Error("no row");
    row.scrollIntoView({ block: "center" });
    const { left, right, top, bottom, height } = box(row);
    expect(height).toBeGreaterThanOrEqual(48);
    for (const [x, y] of [
      [left + 4, top + 4],
      [right - 4, bottom - 4],
    ] as const)
      expect(document.elementFromPoint(x, y)?.closest("a")).toBe(link);
  }
  expect(box(await view.findByRole("button", { name: /^Move to/ })).height).toBe(36);
});

test("the_list_says_in_one_short_line_who_sees_it", async () => {
  const { view } = show(people());
  await view.findByText("Only you see contacts marked Private.");
  cleanup();
  document.body.replaceChildren();
  const wide = show(people(), 900);
  await wide.view.findByText(/Everyone in your household except guests sees the others/);
});
