import { afterEach, describe, expect, it, vi } from "vitest";
import { page, userEvent } from "vitest/browser";
import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { fileId, folderId } from "../../test/fixtures.ts";
import {
  BOOK,
  notePath,
  notesServer,
  openNotes,
} from "../../test/notes-server.ts";
// Loaded here, not while a test waits for it.
import "./note-code.ts";

const TRIPS = folderId(2);
const HOUSE = folderId(3);
const PACKING = fileId(10);
const BREAD = fileId(12);
const PACKING_TEXT = `# Packing list

For the lake house, from **Friday**.

- [x] Shoes and a rain jacket
- [x] Map and the bus tickets
- [ ] Charger
- [ ] Board games

## Food

| What | Who |
| --- | --- |
| Bread, cheese | Kim |
| Coffee | Sam |
`;

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
  document.documentElement.style.removeProperty("--text-scale");
  document.documentElement.style.fontSize = "";
});

/** Synthetic notes in a window of this size. */
async function open(width: number, height: number, path = "/") {
  await page.viewport(width, height);
  const server = notesServer();
  server.books.push({
    id: BOOK,
    name: "Notes",
    own: true,
    shared: false,
    can_edit: true,
  });
  server.books.push({
    id: folderId(9),
    name: "House",
    own: true,
    shared: true,
    can_edit: true,
  });
  server.folders.set(TRIPS, { name: "Trips", parent: BOOK });
  server.folders.set(HOUSE, { name: "Recipes", parent: BOOK });
  const add = (n: number, name: string, parent: string, text: string): void => {
    server.files.set(fileId(n), { name, parent, text, version: 1 });
  };
  add(10, "Packing list.md", TRIPS, PACKING_TEXT);
  add(
    11,
    "Lake house.md",
    TRIPS,
    "Key is with the neighbour. Pack the blue lamp too.",
  );
  add(
    12,
    "Bread.md",
    HOUSE,
    "500 g flour, 350 g water, 10 g salt.\n\nBake at 230 °C. #baking",
  );
  add(13, "Books to read.md", BOOK, "- A novel");
  add(
    14,
    "Garden.md",
    BOOK,
    "Beans in May, not before.\n\nIn October, dig up the dahlias and pack them in dry sand.",
  );
  add(15, "Backpack repair.md", BOOK, "New strap");
  server.texts.set("pack", {
    items: [
      {
        id: fileId(14),
        snippet:
          "Beans in May, not before.\n\nIn October, dig up the dahlias and <b>pack</b> them in dry sand.",
      },
      {
        id: fileId(11),
        snippet: "Key is with the neighbour. <b>Pack</b> the blue lamp too.",
      },
    ],
  });
  document.body.style.margin = "0";
  document.body.style.blockSize = "100vh";
  const app = openNotes(server, path);
  app.el.style.blockSize = "100vh";
  cleanup.push(() => app.unmount());
  return { ...app, server };
}

/** Keeps a picture for a review: `VITE_CAPTURE=../../.shots pnpm exec vitest run <this file>`. */
const shot = async (name: string): Promise<void> => {
  const out: unknown = import.meta.env["VITE_CAPTURE"];
  if (typeof out === "string")
    await page.screenshot({ path: `${out}/notes-${name}.png` });
};

/** Bread has a tag and a link from the packing list. */
function linked(server: ReturnType<typeof notesServer>): void {
  server.linked.set(BREAD, [PACKING]);
  server.tags.set("baking", [BREAD]);
}

/** Nothing reaches past the window. */
function fits(el: HTMLElement): void {
  expect(document.documentElement.scrollWidth).toBeLessThanOrEqual(
    window.innerWidth,
  );
  for (const button of el.querySelectorAll<HTMLElement>("button")) {
    if (!button.checkVisibility()) continue;
    const box = button.getBoundingClientRect();
    expect(box.right, button.textContent).toBeLessThanOrEqual(
      window.innerWidth,
    );
    expect(box.left, button.textContent).toBeGreaterThanOrEqual(0);
  }
}

describe("Notes in a browser", () => {
  it("a_wide_window_shows_folders_and_note", async () => {
    const { el } = await open(980, 640, notePath(PACKING));
    await expect
      .element(page.getByText(/Shoes and a rain jacket/))
      .toBeVisible();
    await expect
      .element(page.getByRole("treeitem", { name: "Lake house" }))
      .toBeVisible();
    fits(el);
    await shot("wide");
  });

  it.each([
    [559, 1, false],
    [560, 1, true],
    [740, 1.5, false],
    [740, 2, false],
    [1200, 2, true],
  ])(
    "at_%s_px_and_text_times_%s_the_folders_are_beside_the_note_%s",
    async (width, scale, beside) => {
      document.documentElement.style.fontSize = `${String(16 * scale)}px`;
      document.documentElement.style.setProperty("--text-scale", String(scale));
      const { el } = await open(width, 640, notePath(PACKING));
      await expect
        .element(page.getByText(/Shoes and a rain jacket/))
        .toBeVisible();
      expect(el.querySelector('[role="tree"]') !== null).toBe(beside);
      fits(el);
    },
  );

  it("a_phone_goes_from_folders_to_note_and_back", async () => {
    const { el } = await open(390, 760);
    await expect.element(page.getByRole("tree")).toBeVisible();
    fits(el);
    await shot("phone-list");
    await userEvent.click(page.getByRole("treeitem", { name: "Trips" }));
    await userEvent.click(page.getByRole("treeitem", { name: "Packing list" }));
    await expect
      .element(page.getByText(/Shoes and a rain jacket/))
      .toBeVisible();
    expect(el.querySelector('[role="tree"]')).toBeNull();
    fits(el);
    await shot("phone-note");
    await userEvent.click(
      page.getByRole("button", { name: "Back to the notes" }),
    );
    await expect.element(page.getByRole("tree")).toBeVisible();
  });

  it("the_keyboard_opens_a_note_by_name", async () => {
    await open(980, 640);
    await expect.element(page.getByRole("tree")).toBeVisible();
    await userEvent.keyboard("{Control>}o{/Control}");
    await userEvent.keyboard("pack");
    await expect
      .element(page.getByRole("option", { name: "Packing list Trips" }))
      .toBeVisible();
    await expect
      .element(page.getByRole("group", { name: "In the text" }))
      .toBeVisible();
    await shot("open-note");
    await userEvent.keyboard("{Enter}");
    await expect
      .element(page.getByText(/Shoes and a rain jacket/))
      .toBeVisible();
  });

  it("a_word_in_the_text_opens_its_note_on_a_phone", async () => {
    const { el } = await open(390, 760);
    await userEvent.click(page.getByRole("button", { name: "Open a note" }));
    await userEvent.fill(page.getByRole("combobox"), "pack");
    const match = page.getByRole("option", { name: /^Garden/ });
    await expect.element(match).toBeVisible();
    fits(el);
    // Quiet, but there for a screen reader before it has something to say.
    await expect
      .element(page.getByRole("dialog").getByRole("status"))
      .toBeInTheDocument();
    // The word that was found is in view, not cut off.
    const [row, mark] = [
      match.element(),
      match.element().querySelector("mark"),
    ].map((one) => one?.getBoundingClientRect());
    expect(mark?.bottom).toBeLessThanOrEqual(row?.bottom ?? 0);
    expect(mark?.right).toBeLessThanOrEqual(row?.right ?? 0);
    await shot("phone-open-note");
    await userEvent.click(match);
    await expect.element(page.getByText(/Beans in May/)).toBeVisible();
  });

  it("typing_saves_on_leaving", async () => {
    const { server } = await open(980, 640, notePath(PACKING));
    await userEvent.click(
      page.getByRole("textbox", { name: "Text of Packing list" }),
    );
    await userEvent.keyboard("{Control>}{Home}{/Control}New ");
    await shot("edit");
    await userEvent.click(page.getByRole("treeitem", { name: "Garden" }));
    await expect.element(page.getByText(/Beans in May/)).toBeVisible();
    await expect
      .poll(() => server.files.get(PACKING)?.text)
      .toBe(`New ${PACKING_TEXT}`);
  });

  it("a_new_note_is_named_by_its_first_line", async () => {
    const { el, server } = await open(980, 640);
    await userEvent.click(page.getByRole("button", { name: "New note" }));
    await expect
      .element(page.getByRole("textbox", { name: "Text of the new note" }))
      .toHaveFocus();
    await shot("new-empty");
    await userEvent.keyboard("# Shopping{Enter}{Enter}- Milk{Enter}Apples");
    fits(el);
    await userEvent.keyboard("{Control>}s{/Control}");
    await expect
      .element(page.getByRole("treeitem", { name: "Shopping" }))
      .toBeVisible();
    expect([...server.files.values()].at(-1)).toMatchObject({
      name: "Shopping.md",
      text: "# Shopping\n\n- Milk\n- Apples",
    });
    await shot("new-saved");
  });

  it("the_menu_holds_the_other_notebooks", async () => {
    const { el } = await open(390, 760);
    await userEvent.click(
      page.getByRole("button", { name: "Notes", exact: true }),
    );
    await expect
      .element(page.getByRole("menuitem", { name: "House" }))
      .toBeVisible();
    await expect
      .element(page.getByRole("menuitem", { name: /New notebook/ }))
      .toBeVisible();
    fits(el);
    await shot("menu");
  });

  it("names_are_offered_at_the_caret", async () => {
    const { el, server } = await open(390, 760, notePath(PACKING));
    await userEvent.click(
      page.getByRole("textbox", { name: "Text of Packing list" }),
    );
    await userEvent.keyboard("{Control>}{End}{/Control}{Enter}Bake [[[[br");
    const offer = page.getByRole("option", { name: "Bread Recipes" });
    await expect.element(offer).toBeVisible();
    const box = offer.element().getBoundingClientRect();
    expect(box.right).toBeLessThanOrEqual(390);
    expect(box.bottom).toBeLessThanOrEqual(760);
    fits(el);
    await shot("suggest");
    await userEvent.keyboard("{Enter}");
    await userEvent.keyboard("{ArrowLeft}");
    await userEvent.click(page.getByRole("button", { name: "Open Bread" }));
    await expect.element(page.getByText(/500 g flour/)).toBeVisible();
    await expect
      .poll(() => server.files.get(PACKING)?.text)
      .toContain("Bake [[Bread]]");
  });

  it("a_note_shows_its_tag_and_what_links_to_it", async () => {
    const { el, server } = await open(980, 640);
    linked(server);
    await userEvent.click(page.getByRole("treeitem", { name: "Recipes" }));
    await userEvent.click(page.getByRole("treeitem", { name: "Bread" }));
    await expect
      .element(page.getByRole("heading", { name: "Linked from" }))
      .toBeVisible();
    await expect
      .element(page.getByRole("button", { name: "#baking, 1 note" }))
      .toBeVisible();
    fits(el);
    await shot("linked");
    await userEvent.click(page.getByRole("link", { name: "Packing list" }));
    await expect
      .element(page.getByText(/Shoes and a rain jacket/))
      .toBeVisible();
  });

  it("the_rename_says_what_it_changes", async () => {
    const { el, server } = await open(390, 760, notePath(BREAD));
    linked(server);
    await userEvent.click(page.getByRole("button", { name: "More" }));
    await userEvent.click(page.getByRole("menuitem", { name: "Rename" }));
    await expect
      .element(page.getByRole("textbox", { name: "Name" }))
      .toHaveFocus();
    await userEvent.keyboard("Sourdough");
    await expect
      .element(page.getByText("1 note links here and will get the new name."))
      .toBeVisible();
    fits(el);
    await shot("rename");
    await userEvent.keyboard("{Enter}");
    await expect
      .element(page.getByRole("heading", { name: "Sourdough", level: 1 }))
      .toBeVisible();
  });

  it("too_many_links_offer_to_rename_only_the_note", async () => {
    const { el, server } = await open(390, 760, notePath(BREAD));
    const packing = server.files.get(PACKING);
    if (!packing) throw new Error("no note to copy");
    const many = Array.from({ length: 240 }, (_, number) =>
      fileId(1000 + number),
    );
    many.forEach((id, number) => {
      server.files.set(id, { ...packing, name: `Trip ${String(number)}.md` });
    });
    server.linked.set(BREAD, many);
    await userEvent.click(page.getByRole("button", { name: "More" }));
    await userEvent.click(page.getByRole("menuitem", { name: "Rename" }));
    await expect
      .element(page.getByRole("textbox", { name: "Name" }))
      .toHaveFocus();
    await userEvent.keyboard("Sourdough");
    await expect
      .element(page.getByRole("button", { name: "Rename only the note" }))
      .toBeVisible();
    fits(el);
    await shot("rename-only");
  });
});

describe("Notes with large text", () => {
  it.each([
    [1, 32],
    [1.5, 43],
    [2, 54],
  ])("the_rows_of_the_list_grow_with_text_%f", async (scale, height) => {
    document.documentElement.style.setProperty("--text-scale", String(scale));
    const { el } = await open(320, 640);
    await vi.waitFor(() => {
      const rows = [...el.querySelectorAll<HTMLElement>("[role=treeitem]")];
      expect(rows.length).toBeGreaterThan(2);
      const tops = rows.map((row) => row.getBoundingClientRect().top);
      for (const [at, row] of rows.entries()) {
        expect(row.offsetHeight).toBe(height);
        if (at) expect(tops[at]).toBe((tops[at - 1] ?? 0) + height);
      }
    });
  });

  it.each([
    ["Packing list", PACKING],
    ["Lake house", fileId(11)],
  ])(
    "a_long_word_in_the_title_of_%s_breaks_with_a_hyphen",
    async (name, note) => {
      const { el } = await open(320, 640, notePath(note));
      // The editor loads after the list.
      await vi.waitFor(
        () => {
          expect(el.querySelector(".cm-line")).not.toBeNull();
        },
        { timeout: 10_000 },
      );
      const title = [
        ...el.querySelectorAll<HTMLElement>("h1, [role=heading]"),
      ].find((each) => each.textContent.includes(name));
      if (!title) throw new Error("no title");
      expect(getComputedStyle(title).hyphens).toBe("auto");
      const text = [...el.querySelectorAll(".cm-line")].at(-1);
      if (!text) throw new Error("no text");
      expect(getComputedStyle(text).hyphens).toBe("manual");
    },
  );
});
