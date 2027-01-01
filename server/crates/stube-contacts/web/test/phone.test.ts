import { cleanup, waitFor } from "@testing-library/svelte";
import { afterEach, expect, test, vi } from "vitest";
import { page } from "vitest/browser";
import {
  arrow,
  iPhone,
  touchScreen,
} from "../../../../../web/packages/ui/test/iphone.ts";
import { largeText } from "../../../../../web/packages/ui/test/large-text.ts";
import "../../../../../web/packages/tokens/dist/fonts.css";
import {
  ada,
  entry,
  Fake,
  own,
  person,
  route,
  shop,
  show,
  sound,
} from "./fake.ts";

afterEach(async () => {
  cleanup();
  vi.restoreAllMocks();
  document.body.removeAttribute("style");
  window.scrollTo(0, 0);
  await page.viewport(360, 740);
  document.body.replaceChildren();
  document.documentElement.removeAttribute("style");
});

const box = (element: Element) => element.getBoundingClientRect();
const people = () => {
  const fake = new Fake({ "ada.vcf": ada, "shop.vcf": shop });
  fake.put(
    "ben.vcf",
    person({ name: "Ben Sample", phones: [entry("+1 202 555 0120")] }),
    own,
  );
  return fake;
};
/** The two halves of the birthday that are beside or below each other. */
const apart = (a: DOMRect, b: DOMRect) =>
  a.right <= b.left ||
  b.right <= a.left ||
  a.bottom <= b.top ||
  b.bottom <= a.top;

test("large_text_keeps_the_list_usable", async () => {
  largeText();
  const { container, view } = show(people(), 320);
  const option = await view.findByRole("option", { name: /Ben/ });
  for (const name of ["New contact", "More actions"])
    expect(box(view.getByRole("button", { name })).right).toBeLessThanOrEqual(
      320,
    );
  // Both lines of a contact are inside its row, and the list shows some of them.
  const [name, about] = [...option.querySelectorAll("bdi")].map(box);
  expect(name?.top).toBeGreaterThanOrEqual(box(option).top);
  expect(about?.bottom).toBeLessThanOrEqual(box(option).bottom);
  expect(box(view.getByRole("listbox")).height).toBeGreaterThanOrEqual(
    2 * box(option).height,
  );
  // The letter that starts a group keeps clear of the picture beside it.
  const letter = option.querySelector(".letter");
  const letters = document.createRange();
  if (letter) letters.selectNodeContents(letter);
  const end = box(letter?.nextElementSibling ?? option).left;
  expect(end - letters.getBoundingClientRect().right).toBeGreaterThanOrEqual(8);
  await sound(container);
});

test("a_large_browser_font_ends_a_long_name_with_dots", async () => {
  // A browser's own text size makes every rem larger too.
  document.documentElement.style.fontSize = "32px";
  const fake = people();
  fake.put(
    "long.vcf",
    person({ name: "Alexandra Example-Longname", phones: [] }),
    own,
  );
  const { view } = show(fake, 320);
  const option = await view.findByRole("option", { name: /Longname/ });
  const list = box(view.getByRole("listbox"));
  for (const line of option.querySelectorAll("bdi"))
    expect(box(line).right).toBeLessThanOrEqual(list.right);
  expect(option.scrollWidth).toBeLessThanOrEqual(option.clientWidth);
});

test.each([
  [719, 1, false],
  [720, 1, true],
  [740, 1.5, false],
  [740, 2, false],
  [1000, 2, false],
  [1500, 2, true],
])(
  "at_%s_px_and_text_times_%s_a_contact_is_beside_the_list_%s",
  async (width, scale, beside) => {
    document.documentElement.style.fontSize = `${String(16 * scale)}px`;
    largeText(scale);
    const { view } = show(
      new Fake({ "ada.vcf": ada }, route("ada.vcf")),
      width,
    );
    const edit = await view.findByRole("button", { name: "Edit" });
    await waitFor(() => {
      expect(view.queryByRole("listbox") !== null).toBe(beside);
    });
    const person = edit.closest(".person");
    if (!person) throw new Error("no contact");
    expect(box(person).width).toBeGreaterThanOrEqual(300 * scale);
    expect(box(edit).right).toBeLessThanOrEqual(width);
  },
);

test("large_text_leaves_the_screen_to_the_fields_of_the_form", async () => {
  largeText();
  const { container, view, press } = show(people(), 320);
  await view.findByRole("option", { name: /Ben/ });
  await press("New contact");
  const save = await view.findByRole("button", { name: "Save" });
  const line = save.closest(".actions");
  if (!line) throw new Error("no line with Save");
  expect(getComputedStyle(line).position).toBe("static");
  largeText(1);
  expect(getComputedStyle(line).position).toBe("sticky");
  await sound(container);
});

test("large_text_keeps_the_form_apart", async () => {
  largeText();
  const { container, view, press } = show(
    new Fake({ "ada.vcf": ada }, route("ada.vcf")),
    320,
  );
  await press("Edit");
  const day = box(await view.findByLabelText("Day"));
  const month = box(view.getByRole("combobox", { name: "Month" }));
  const year = box(view.getByLabelText("Year"));
  expect([apart(day, month), apart(month, year), apart(day, year)]).toEqual([
    true,
    true,
    true,
  ]);
  await sound(container);
});

// The page is seen in a font of the device until its own font is there, and some are wide.
test.each(['"Atkinson Hyperlegible Next"', 'Verdana, "DejaVu Sans"'])(
  "the_initials_stay_inside_their_circle in %s",
  async (font) => {
    document.documentElement.style.setProperty("--font-sans", font);
    if (font.includes("Atkinson"))
      expect(await document.fonts.load(`550 14px ${font}`)).not.toEqual([]);
    const fake = new Fake(
      { "max.vcf": person({ name: "Max Wood" }) },
      route("max.vcf"),
    );
    const { container, view, press } = show(fake, 320);
    await view.findByRole("button", { name: "Edit" });
    const letters = () => {
      const all = [...container.querySelectorAll(".avatar .letters")];
      const shown = all.find((one) => box(one).width > 0);
      const circle = shown?.parentElement;
      return {
        size: shown && parseFloat(getComputedStyle(shown).fontSize),
        part: shown && circle && box(shown).width / box(circle).width,
      };
    };
    const fits = () => {
      for (const scale of [1.3, 2]) {
        largeText(scale);
        expect(letters().part, String(scale)).toBeLessThanOrEqual(0.85);
      }
      largeText(1);
    };
    expect(letters().size).toBe(32);
    fits();
    await press("Edit");
    await view.findByLabelText("Day");
    expect(letters().size).toBe(22);
    fits();
  },
);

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
  expect(who.compareDocumentPosition(first)).toBe(
    Node.DOCUMENT_POSITION_FOLLOWING,
  );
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
  expect(
    box(await view.findByRole("button", { name: /^Move to/ })).height,
  ).toBe(36);
});

test("the_list_says_in_one_short_line_who_sees_it", async () => {
  const { view } = show(people());
  await view.findByText("Only you see contacts marked Private.");
  cleanup();
  document.body.replaceChildren();
  const wide = show(people(), 900);
  await wide.view.findByText(
    /Everyone in your household except guests sees the others/,
  );
});

/** A new contact, with the keyboard open for `name`, after Safari moved the page by `moved`. */
async function typing(
  name: string,
  width: number,
  height: number,
  left: number,
  moved: number,
) {
  await page.viewport(width, height);
  document.body.style.margin = "0";
  touchScreen();
  const { container, view, press } = show(people(), width);
  const { keyboard } = await iPhone(container, 41);
  await press("New contact");
  const field = await view.findByLabelText(name);
  field.focus();
  // The desktop keeps its title bar unless the phone is held sideways.
  keyboard(left, moved, width < height);
  return { field, save: view.getByRole("button", { name: "Save" }) };
}

test.each([
  ["First name", 390, 635, 384, 0],
  ["Job title", 390, 635, 384, 180],
  ["Job title", 390, 635, 384, 330],
  // The page zoom of Safari at 150 percent.
  ["First name", 268, 397, 256, 0],
  ["Job title", 268, 397, 256, 186],
])(
  "a_keyboard_leaves_%s_and_save_in_view: %s by %s, %s left",
  async (name, width, height, left, moved) => {
    const { field, save } = await typing(name, width, height, left, moved);
    await waitFor(() => {
      expect(box(save).bottom).toBeLessThanOrEqual(left);
      expect(box(field).bottom).toBeLessThanOrEqual(box(save).top);
      expect(box(field).top).toBeGreaterThanOrEqual(0);
    });
  },
);

test("the_line_with_save_does_not_take_the_few_lines_of_a_phone_held_sideways", async () => {
  const { field } = await typing("Job title", 750, 219, 50, 119);
  await waitFor(() => {
    expect(box(field).top).toBeGreaterThanOrEqual(0);
    expect(box(field).bottom).toBeLessThanOrEqual(50);
  });
  const { left, top, width, height } = box(field);
  expect(document.elementFromPoint(left + width / 2, top + height / 2)).toBe(
    field,
  );
});

test.each([
  ["First name", "Last name", 750, 219, 50, 119],
  ["Company", "Job title", 750, 219, 50, 119],
])(
  "safaris_arrow_goes_from_%s_to_%s",
  async (name, next, width, height, left, moved) => {
    const { field } = await typing(name, width, height, left, moved);
    await waitFor(() => {
      expect(box(field).top).toBeLessThan(left);
      const to = arrow(field) as HTMLInputElement | undefined;
      expect(to?.labels?.[0]?.textContent).toBe(next);
    });
  },
);
