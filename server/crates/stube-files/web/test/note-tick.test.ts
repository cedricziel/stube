import { fireEvent, waitFor } from "@testing-library/dom";
import { beforeAll, describe, expect, it, vi } from "vitest";
import { signed, spots } from "../src/note-tick.ts";
import { parseNote } from "../src/note-tree.ts";
import { axeViolations } from "./axe.ts";
import { fileId, problem } from "./fixtures.ts";
import {
  type NotesServer,
  filled,
  notePath,
  openNotes,
} from "./notes-server.ts";
import { open } from "./note-window.ts";
import { saveNow, textOf, write } from "./writing.ts";

const LIST =
  "# Shop\r\n\r\n- [ ] Milk\r\n- [x] **Eggs** from [Sam](https://sam.example)\r\n  * [X]\tBread\n";

/** `source` with the checkbox number `nth` set to `done`. */
function tick(source: string, nth: number, done: boolean): string {
  const at = [...spots(parseNote(source) ?? [])][nth];
  if (at === undefined) throw new Error("no such checkbox");
  return signed(source, new Map([[at, done]]));
}

describe("The sign of a checkbox", () => {
  it("only_the_sign_changes", () => {
    expect(tick(LIST, 0, true)).toBe(LIST.replace("[ ]", "[x]"));
    expect(tick(LIST, 1, false)).toBe(LIST.replace("[x]", "[ ]"));
    expect(tick(LIST, 2, false)).toBe(LIST.replace("[X]", "[ ]"));
    // A sign that says the same already stays as it was typed.
    expect(tick(LIST, 2, true)).toBe(LIST);
  });

  it.each([
    ["a byte order mark", "\uFEFF- [ ] a"],
    ["properties", "\uFEFF---\r\ntags: x\r\n---\r\n- [ ] a"],
    ["signs outside the basic plane", "🧺 😀\n\n1. [ ] a"],
    ["a quote and a list in a list", "> - - [ ] a"],
    ["a tab", "-\t[ ] a"],
    ["a line of its own", "-\n  [ ] a"],
  ])("line_endings_stay (%s)", (_, source) => {
    expect(tick(source, 0, true)).toBe(source.replace("[ ]", "[x]"));
  });

  it("a_checkbox_in_a_code_block_is_none", () => {
    for (const source of [
      "```\n- [ ] a\n```",
      "    - [ ] a",
      "`- [ ] a`",
      "[ ] a",
      "- a [ ] b",
      "- [ ]a",
      "- \\[ ] a",
    ])
      expect([...spots(parseNote(source) ?? [])], source).toEqual([]);
  });
});

type Win = ReturnType<typeof open>;
const box = (win: { ui: Win["ui"] }, name: string) =>
  win.ui.findByRole<HTMLInputElement>("checkbox", { name });
/** Files with a note that is a list, once its boxes can be ticked. */
async function shop(text = "- [ ] Milk\n- [ ] Eggs\n", may = ["edit"]) {
  const win = open(may, null);
  win.file.text = text;
  // The page to write in takes the place of the formatted note.
  await win.ui.findByRole("textbox", { name: /^Text of/ });
  /** The first box, which is drawn anew when it changes. */
  const milk = (): HTMLInputElement => {
    const [first] = win.ui.getAllByRole<HTMLInputElement>("checkbox");
    if (!first) throw new Error("no box");
    return first;
  };
  return { win, milk };
}
const said = (win: Win, words: RegExp) =>
  waitFor(() => {
    expect(win.ctx.calls.toast.map(({ message }) => message).join()).toMatch(
      words,
    );
  }, SOON);
/** Longer than the two seconds in which ticks are collected. */
const SOON = { timeout: 4000 };

describe("Ticking in Files", () => {
  it("a_tick_is_saved_in_place", async () => {
    const { win, milk } = await shop();
    expect(await axeViolations(win.el)).toEqual([]);
    fireEvent.click(milk());
    expect(milk().checked).toBe(true);
    await waitFor(() => {
      expect(win.file.text).toBe("- [x] Milk\n- [ ] Eggs\n");
    }, SOON);
    expect(win.server.puts.map((put) => put.ifMatch)).toEqual(['"1"']);
    // The next one is for the version the first one made.
    fireEvent.click(await box(win, "Eggs"));
    fireEvent.click(milk());
    await waitFor(() => {
      expect(win.file.text).toBe("- [ ] Milk\n- [x] Eggs\n");
    }, SOON);
    expect(win.server.puts.map((put) => put.ifMatch)).toEqual(['"1"', '"2"']);
    expect(win.server.creates).toEqual([]);
  }, 12_000);

  it("a_line_added_meanwhile_stays", async () => {
    const { win, milk } = await shop();
    Object.assign(win.file, {
      text: "Hello\n\n- [ ] Tea\n- [ ] Milk\n- [x] Eggs\n",
      version: 2,
    });
    fireEvent.click(milk());
    await waitFor(() => {
      expect(win.file.text).toBe(
        "Hello\n\n- [ ] Tea\n- [x] Milk\n- [x] Eggs\n",
      );
    }, SOON);
    expect((await box(win, "Tea")).checked).toBe(false);
    expect((await box(win, "Milk")).checked).toBe(true);
    expect((await box(win, "Eggs")).checked).toBe(true);
    expect(win.server.creates).toEqual([]);
    expect(win.ctx.calls.toast).toEqual([]);
  });

  it.each([
    ["removed", "- [ ] Tea\n"],
    ["changed", "- [ ] Milk, two\n"],
    ["there twice", "- [ ] Milk\n- [ ] Tea\n- [ ] Milk\n"],
    ["in code now", "```\n- [ ] Milk\n```\n- [ ] Tea\n"],
  ])("a_line_that_is_gone_writes_nothing (%s)", async (_, text) => {
    const { win, milk } = await shop();
    Object.assign(win.file, { text, version: 2 });
    fireEvent.click(milk());
    await said(win, /changed meanwhile/);
    expect(win.file).toMatchObject({ text, version: 2 });
    expect(win.server.creates).toEqual([]);
    for (const one of await win.ui.findAllByRole<HTMLInputElement>("checkbox"))
      expect(one.checked).toBe(false);
  });

  it("a_line_that_was_there_twice_is_not_guessed", async () => {
    const { win, milk } = await shop("- [ ] Milk\n- [ ] Eggs\n- [ ] Milk\n");
    Object.assign(win.file, { text: "- [ ] Milk\n", version: 2 });
    fireEvent.click(milk());
    await said(win, /changed meanwhile/);
    expect(win.file.text).toBe("- [ ] Milk\n");
  });

  it("quick_ticks_make_one_version", async () => {
    const { win, milk } = await shop();
    fireEvent.click(milk());
    fireEvent.click(await box(win, "Eggs"));
    await waitFor(() => {
      expect(win.file.version).toBe(2);
    }, SOON);
    expect(win.file.text).toBe("- [x] Milk\n- [x] Eggs\n");
    expect(win.server.puts).toHaveLength(1);
    // Ticked and cleared again is no change.
    fireEvent.click(milk());
    fireEvent.click(milk());
    await new Promise((resolve) => setTimeout(resolve, 2300));
    expect(win.server.puts).toHaveLength(1);
  }, 10_000);

  it("a_tick_during_a_save_is_saved_after_it", async () => {
    const { win, milk } = await shop();
    let go = (): void => undefined;
    win.server.state.hold = new Promise<void>((resolve) => (go = resolve));
    fireEvent.click(milk());
    await new Promise((resolve) => setTimeout(resolve, 2300));
    fireEvent.click(await box(win, "Eggs"));
    fireEvent.click(milk());
    go();
    await waitFor(() => {
      expect(win.file.version).toBe(3);
    }, SOON);
    expect(win.file.text).toBe("- [ ] Milk\n- [x] Eggs\n");
    expect(milk().checked).toBe(false);
  }, 10_000);

  it("a_lost_answer_makes_no_second_version", async () => {
    const { win, milk } = await shop();
    let lost = 2;
    win.server.state.fail = (method) =>
      method === "PUT" && lost-- > 0 ? "lost" : undefined;
    fireEvent.click(milk());
    await said(win, /didn't confirm/);
    expect(milk().checked).toBe(false);
    // Both tries and the person's own had one key.
    fireEvent.click(milk());
    await new Promise((resolve) => setTimeout(resolve, 2300));
    await waitFor(() => {
      expect(milk().checked).toBe(true);
    });
    expect(win.file).toMatchObject({
      text: "- [x] Milk\n- [ ] Eggs\n",
      version: 2,
    });
    expect(win.server.puts).toHaveLength(1);
  }, 10_000);

  it("a_viewer_cannot_tick", async () => {
    const win = open(["view"]);
    win.file.text = "- [x] Milk\n";
    expect(await win.ui.findByRole("img", { name: "Done" })).toBeTruthy();
    await waitFor(() => {
      expect(
        win.ctx.calls.api.filter((call) => call === "POST /api/v1/authz/check"),
      ).toHaveLength(2);
    });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(win.ui.queryByRole("checkbox")).toBeNull();
  });

  it.each([
    [
      403,
      "urn:stube:problem:forbidden",
      /You can view this note but not change it\. .*not saved/,
    ],
    [
      404,
      "urn:stube:problem:not-found",
      /You can no longer open this note\. .*not saved/,
    ],
    [
      507,
      "urn:stube:problem:insufficient-storage",
      /enough storage space\. .*not saved/,
    ],
  ])("without_access_the_tick_goes_back (%s)", async (status, type, words) => {
    const { win, milk } = await shop();
    win.server.state.fail = (method) =>
      method === "PUT" ? problem(status, type) : undefined;
    fireEvent.click(milk());
    await said(win, words);
    expect(milk().checked).toBe(false);
    expect(win.file.version).toBe(1);
  });

  it.each(["the app goes to the background", "the window closes"])(
    "a_tick_is_saved_when %s",
    async (how) => {
      const { win, milk } = await shop();
      fireEvent.click(milk());
      if (how === "the window closes") win.ctx.window.close();
      else {
        const state = vi
          .spyOn(document, "visibilityState", "get")
          .mockReturnValue("hidden");
        const hidden = vi
          .spyOn(document, "hidden", "get")
          .mockReturnValue(true);
        fireEvent(document, new Event("visibilitychange"));
        state.mockRestore();
        hidden.mockRestore();
      }
      await waitFor(() => {
        expect(win.file.text).toContain("[x] Milk");
      });
    },
  );
});

describe("Ticking in Notes", () => {
  beforeAll(async () => {
    await import("../src/notes/Notes.svelte");
  });
  const PACKING = fileId(10);
  function pack(change?: (server: NotesServer) => void) {
    const server = filled();
    const file = server.files.get(PACKING);
    if (!file) throw new Error("no note");
    file.text = "- [ ] Map\n- [ ] Shoes\n";
    change?.(server);
    return { app: openNotes(server, notePath(PACKING)), server, file };
  }

  it("a_tick_is_saved_in_the_note", async () => {
    const { app, file, server } = pack();
    const map = await box(app, "Map");
    fireEvent.click(map);
    await waitFor(() => {
      expect(file.text).toBe("- [x] Map\n- [ ] Shoes\n");
    }, SOON);
    expect((await box(app, "Map")).checked).toBe(true);
    expect(server.files.size).toBe(3);
    // What is typed next goes on from the version the tick made.
    fireEvent.click(await box(app, "Shoes"));
    const note = app.ui.getByRole("textbox");
    expect(textOf(note)).toBe("- [x] Map\n- [x] Shoes\n");
    write(note, "- [x] Map\n");
    saveNow(note);
    await waitFor(() => {
      expect(file.text).toBe("- [x] Map\n");
    });
    expect(server.files.size).toBe(3);
    await app.unmount();
  }, 10_000);

  it("leaving_the_note_saves_the_tick", async () => {
    const { app, file } = pack();
    fireEvent.click(await box(app, "Map"));
    fireEvent.click(app.ui.getByRole("treeitem", { name: "Garden" }));
    await app.ui.findByText("Beans in May");
    fireEvent.click(app.ui.getByRole("treeitem", { name: "Packing list" }));
    expect((await box(app, "Map")).checked).toBe(true);
    expect(file).toMatchObject({
      text: "- [x] Map\n- [ ] Shoes\n",
      version: 2,
    });
    await app.unmount();
  });

  it("someone_elses_line_stays_and_no_note_is_made", async () => {
    const { app, file, server } = pack();
    const map = await box(app, "Map");
    Object.assign(file, { text: "- [ ] Tent\n- [ ] Map\n", version: 2 });
    fireEvent.click(map);
    await waitFor(() => {
      expect(file.text).toBe("- [ ] Tent\n- [x] Map\n");
    }, SOON);
    expect((await box(app, "Tent")).checked).toBe(false);
    expect(server.files.size).toBe(3);
    await app.unmount();
  });

  it("a_viewer_of_the_notebook_cannot_tick", async () => {
    const { app } = pack((server) => {
      const [book] = server.books;
      if (book)
        server.books[0] = {
          ...book,
          own: false,
          shared: true,
          can_edit: false,
        };
    });
    expect(
      await app.ui.findAllByRole("img", { name: "Not done" }),
    ).toHaveLength(2);
    expect(app.ui.queryByRole("checkbox")).toBeNull();
    await app.unmount();
  });
});
