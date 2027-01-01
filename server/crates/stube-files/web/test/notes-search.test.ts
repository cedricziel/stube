import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { excerpt } from "../src/notes/in-text.ts";
import { axeViolations } from "./axe.ts";
import { fileId, problem } from "./fixtures.ts";
import { BOOK, type NotesServer, filled, openNotes } from "./notes-server.ts";

const PACKING = fileId(10);
const GARDEN = fileId(11);
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

const searches = (server: NotesServer): string[] =>
  server.log.filter((line) => line.includes("/search?"));

async function find(server: NotesServer, words?: string) {
  const app = openNotes(server);
  cleanup.push(() => app.unmount());
  await app.ui.findByRole("tree");
  fireEvent.keyDown(app.el, { key: "o", ctrlKey: true });
  const dialog = within(await app.ui.findByRole("dialog"));
  const input = dialog.getByRole("combobox");
  const type = (value: string): void =>
    void fireEvent.input(input, { target: { value } });
  if (words !== undefined) type(words);
  const found = (): string[] =>
    dialog
      .queryAllByRole("option")
      .map((o) => o.textContent.replace(/\s+/g, " ").trim());
  const chosen = (): string | undefined =>
    dialog
      .queryAllByRole("option")
      .find((o) => o.getAttribute("aria-selected") === "true")?.textContent;
  return { ...app, dialog, input, type, found, chosen };
}

describe("Find a note by its text", () => {
  it("text_matches_follow_the_names", async () => {
    const server = filled();
    server.texts.set("pack", {
      items: [
        { id: GARDEN, snippet: "Beans\n<b>pack</b> the seeds" },
        { id: PACKING, snippet: "<b>Packing</b> list" },
        // Not in the list of notes: a file that is no note, or below a folder with a dot.
        { id: fileId(99), snippet: "<b>pack</b>" },
      ],
    });
    const { found, dialog, el } = await find(server, "pack");
    await waitFor(() => {
      expect(found()).toEqual(["Packing list Trips", "Backpack repair"]);
    });
    const group = within(
      await dialog.findByRole("group", { name: "In the text" }),
    );
    expect(group.getAllByRole("option")).toHaveLength(1);
    expect(found()).toEqual([
      "Packing list Trips",
      "Backpack repair",
      "Garden Beans pack the seeds",
    ]);
    expect(group.getByText("pack").tagName).toBe("MARK");
    expect(await axeViolations(el)).toEqual([]);
    const asked = new URL(
      searches(server)[0]?.split(" ")[1] ?? "",
      "http://stube.test",
    ).searchParams;
    expect(Object.fromEntries(asked)).toEqual({
      q: "pack",
      folder: BOOK,
      media: "text",
    });
  });

  it("typing_on_asks_once", async () => {
    const server = filled();
    const { type } = await find(server, "p");
    for (const words of ["pa", "pac", "pack "]) type(words);
    await waitFor(() => {
      expect(searches(server)).toHaveLength(1);
    });
    expect(searches(server)[0]).toContain("q=pack&");
  });

  it("the_arrows_go_through_both_parts", async () => {
    const server = filled();
    server.texts.set("pack", {
      items: [{ id: GARDEN, snippet: "<b>pack</b> seeds" }],
    });
    const { ui, dialog, input, chosen } = await find(server, "pack");
    await dialog.findByRole("group");
    for (const [key, name] of [
      ["ArrowUp", "Garden"],
      ["ArrowDown", "Packing"],
      ["ArrowUp", "Garden"],
    ] as const) {
      fireEvent.keyDown(input, { key });
      await waitFor(() => {
        expect(chosen()).toContain(name);
      });
    }
    fireEvent.keyDown(input, { key: "Enter" });
    expect(
      await ui.findByRole("textbox", { name: "Text of Garden" }),
    ).toBeTruthy();
    expect(ui.queryByRole("dialog")).toBeNull();
  });

  it("a_late_answer_never_replaces_a_newer_one", async () => {
    const server = filled();
    server.texts.set("bea", {
      items: [{ id: PACKING, snippet: "old <b>bea</b>" }],
    });
    server.texts.set("beans", {
      items: [{ id: GARDEN, snippet: "new <b>beans</b>" }],
    });
    let late = (): void => undefined;
    const real = server.api;
    server.api = {
      ...real,
      fetch: async (path: string, init?: RequestInit) => {
        // It answers although it was given up, as one already on its way does.
        const answer = real.fetch(path, init);
        if (path.includes("q=bea&"))
          await new Promise<void>((done) => (late = done));
        return answer;
      },
    };
    const { type, found } = await find(server, "bea");
    await waitFor(() => {
      expect(searches(server)).toHaveLength(1);
    });
    type("beans");
    await waitFor(() => {
      expect(found()).toEqual(["Garden new beans"]);
    });
    late();
    await new Promise((done) => setTimeout(done, 50));
    expect(found()).toEqual(["Garden new beans"]);
  });

  it("a_failed_search_leaves_the_names", async () => {
    const server = filled();
    server.texts.set("pack", {
      items: [{ id: GARDEN, snippet: "<b>pack</b>" }],
    });
    server.fail = (_, path) =>
      path.includes("/search?")
        ? problem(500, "urn:stube:problem:internal", "Internal error")
        : undefined;
    const { dialog, found } = await find(server, "pack");
    const again = await dialog.findByRole("button", { name: "Try again" });
    expect(
      dialog.getByText("The text of the notes could not be searched."),
    ).toBeTruthy();
    expect(found()).toEqual(["Packing list Trips", "Backpack repair"]);
    server.fail = undefined;
    fireEvent.click(again);
    await waitFor(() => {
      expect(found()).toHaveLength(3);
    });
    expect(dialog.queryByRole("button", { name: "Try again" })).toBeNull();
  });

  it("it_says_when_only_the_best_are_shown", async () => {
    const server = filled();
    server.texts.set("beans", {
      items: [{ id: GARDEN, snippet: "<b>beans</b>" }],
      truncated: true,
    });
    const { dialog, type } = await find(server, "beans");
    expect(
      await dialog.findByText(
        "Only the best matches are shown. Add a word to find others.",
      ),
    ).toBeTruthy();
    type("zebra");
    expect(
      await dialog.findByText("No note with “zebra” in its name or text."),
    ).toBeTruthy();
  });

  it("nothing_here_is_not_nothing_found_when_there_may_be_more", async () => {
    const server = filled();
    server.texts.set("the", { items: [], truncated: true });
    const { dialog, found } = await find(server, "the");
    const said = await dialog.findByText(
      "There may be more notes with these words. Add a word to find them.",
    );
    expect(said.getAttribute("role")).toBe("status");
    expect(dialog.queryByText(/No note with/)).toBeNull();
    expect(found()).toEqual([]);
  });
});

describe("The excerpt", () => {
  it("marks_the_words_and_starts_near_them", () => {
    expect(excerpt("Für den Teig:\n- <b>Hefe</b> und Öl")).toEqual([
      { text: "Für den Teig: - ", found: false },
      { text: "Hefe", found: true },
      { text: " und Öl", found: false },
    ]);
    const long = excerpt(
      `${"Mehl abwiegen und sieben, ".repeat(5)}dann die <b>Hefe</b>`,
    );
    expect(long[0]?.text).toMatch(/^… .{20,45}dann die $/);
    expect(excerpt("No mark: 1 < 2")).toEqual([
      { text: "No mark: 1 < 2", found: false },
    ]);
  });

  it.each([
    ["Sow <b>Meerre", "Meerre"],
    ["Sow <b>Meerrettich</", "Meerrettich"],
    ["Sow <b>Meerrettich</b", "Meerrettich"],
    ["Sow <b>", undefined],
    ["Sow <b", undefined],
    ["Sow <", undefined],
  ])("an_excerpt_cut_off_in_a_mark_shows_no_tag: %s", (snippet, word) => {
    const found = word === undefined ? [] : [{ text: word, found: true }];
    expect(excerpt(snippet)).toEqual([
      { text: "Sow ", found: false },
      ...found,
    ]);
  });

  it("html_in_a_note_stays_text", async () => {
    const server = filled();
    server.texts.set("beans", {
      items: [{ id: GARDEN, snippet: "<i>Sow</i> <img src=x> <b>beans</b>" }],
    });
    const { dialog, found } = await find(server, "beans");
    const row = await dialog.findByRole("option");
    expect(found()).toEqual(["Garden <i>Sow</i> <img src=x> beans"]);
    expect(row.querySelector("i, img, b")).toBeNull();
  });
});
