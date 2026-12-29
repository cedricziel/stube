import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { parseNote } from "../src/note-tree.ts";
import { Tree } from "../src/notes/tree.ts";
import { axeViolations } from "./axe.ts";
import { fileId, folderId } from "./fixtures.ts";
import { BOOK, type NotesServer, filled, notePath, openNotes } from "./notes-server.ts";

const TRIPS = folderId(2);
const PACKING = fileId(10);
const GARDEN = fileId(11);
beforeAll(async () => {
  await import("../src/notes/Notes.svelte");
});
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

/** jsdom has no workers; this one runs the parser in the page. */
beforeAll(async () => {
  const { parseNote } = await import("../src/note-tree.ts");
  class Here {
    onmessage?: (event: { data: unknown }) => void;
    postMessage(source: string): void {
      queueMicrotask(() => this.onmessage?.({ data: parseNote(source) }));
    }
    terminate(): void {
      delete this.onmessage;
    }
  }
  Object.assign(globalThis, { Worker: Here });
});

function open(text: string, server: NotesServer = filled()) {
  const garden = server.files.get(GARDEN);
  if (garden) garden.text = text;
  const app = openNotes(server, notePath(GARDEN));
  cleanup.push(() => app.unmount());
  return { ...app, server };
}

describe("Links between notes", () => {
  it("a_link_opens_the_note", async () => {
    const { ui, el, calls, server } = open("Take the [[packing list#shoes|list]].");
    const packing = server.files.get(PACKING);
    if (packing) packing.text = "# Packing list\n\n## Shoes\n\nTwo pairs";
    const link = await ui.findByRole("link", { name: "list" });
    expect(await axeViolations(el)).toEqual([]);
    fireEvent.click(link);
    expect(await ui.findByText("Two pairs")).toBeTruthy();
    expect(calls.navigate.at(-1)?.path).toContain(`${PACKING}?at=shoes`);
    await waitFor(() => {
      expect(document.activeElement?.textContent).toBe("Shoes");
    });
  });

  it("a_link_goes_to_its_heading_once", async () => {
    const { ui, server, navigate } = open("");
    const packing = server.files.get(PACKING);
    if (!packing) throw new Error("no note");
    packing.text = "Two pairs\n\n## Shoes\n\nBrown ones";
    const heading = async (): Promise<void> => {
      await waitFor(() => {
        expect(document.activeElement?.textContent).toBe("Shoes");
      });
    };
    await ui.findByText("This note is empty");
    navigate(`${notePath(PACKING)}?at=Shoes`);
    await heading();

    fireEvent.click(ui.getByRole("button", { name: "Edit" }));
    const area = await ui.findByRole<HTMLTextAreaElement>("textbox", { name: "Text of Packing list" });
    fireEvent.input(area, { target: { value: `${area.value}, and red ones` } });
    fireEvent.click(ui.getByRole("button", { name: "Done" }));
    await ui.findByText("Brown ones, and red ones");
    await new Promise((done) => setTimeout(done, 50));
    expect(document.activeElement?.textContent).not.toBe("Shoes");

    // Somebody else's change does not take the person there either.
    const back = ui.getByRole("button", { name: "Edit" });
    back.focus();
    packing.text = "Three pairs\n\n## Shoes";
    packing.version += 1;
    document.dispatchEvent(new Event("visibilitychange"));
    await ui.findByText("Three pairs");
    await new Promise((done) => setTimeout(done, 50));
    expect(document.activeElement).toBe(back);

    navigate(`${notePath(PACKING)}?at=Shoes`);
    await heading();
  });

  it("hidden_and_missing_look_the_same", async () => {
    const server = filled();
    // Somebody else's, outside of what this person may see: the list does not have it.
    const { ui } = open("[[Hidden]] and [[Nowhere]]", server);
    const hidden = await ui.findByRole("link", { name: "Hidden" });
    const missing = ui.getByRole("link", { name: "Nowhere" });
    expect(hidden.className).toBe(missing.className);
    expect(hidden.title).toBe(missing.title);
  });

  it("a_heading_far_down_a_long_note_is_found", async () => {
    const { ui, server, navigate } = open("");
    const packing = server.files.get(PACKING);
    if (packing) packing.text = `${"A line\n\n".repeat(450)}## Shoes`;
    await ui.findByText("This note is empty");
    navigate(`${notePath(PACKING)}?at=Shoes`);
    // The note is drawn in steps, which take their time on a busy machine.
    await waitFor(
      () => {
        expect(document.activeElement?.textContent).toBe("Shoes");
      },
      { timeout: 4000 },
    );
  });

  it("a_missing_note_can_be_made", async () => {
    const { ui, server } = open("[[Trips/Lake house]]");
    fireEvent.click(await ui.findByRole("link", { name: "Trips/Lake house" }));
    expect(await ui.findByRole("textbox", { name: "Text of the new note" })).toHaveProperty(
      "value",
      "# Lake house\n\n",
    );
    fireEvent.click(ui.getByRole("button", { name: "Done" }));
    await ui.findByRole("button", { name: "Edit" });
    expect(ui.getByRole("heading", { name: "Lake house", level: 1 })).toBeTruthy();
    expect([...server.files.values()].at(-1)).toMatchObject({ name: "Lake house.md", parent: TRIPS });
  });

  it("a_link_into_a_missing_folder_leads_to_its_note_afterwards", async () => {
    const { ui, server } = open("[[Allotment/2026/Beds]]");
    const folders = server.folders.size;
    fireEvent.click(await ui.findByRole("link", { name: "Allotment/2026/Beds" }));
    const area = await ui.findByRole("textbox", { name: "Text of the new note" });
    expect(server.folders.size).toBe(folders);
    // The name stays the one in the link.
    fireEvent.input(area, { target: { value: "# Beds this year" } });
    fireEvent.click(ui.getByRole("button", { name: "Done" }));
    await ui.findByRole("button", { name: "Edit" });
    const made = [...server.files.values()].at(-1);
    const year = server.folders.get(made?.parent ?? "");
    expect(made?.name).toBe("Beds.md");
    expect(year?.name).toBe("2026");
    expect(server.folders.get(year?.parent ?? "")).toEqual({ name: "Allotment", parent: BOOK });

    fireEvent.click(await ui.findByRole("treeitem", { name: "Garden" }));
    fireEvent.click(await ui.findByRole("link", { name: "Allotment/2026/Beds" }));
    await ui.findByRole("heading", { name: "Beds", level: 1 });
    expect(ui.queryByRole("textbox")).toBeNull();
    expect(server.files.size).toBe(4);
  });

  it("a_link_to_a_hidden_name_starts_no_note", async () => {
    const { ui, calls } = open("[[.old/Plan]]");
    fireEvent.click(await ui.findByRole("link", { name: ".old/Plan" }));
    expect(calls.toast.at(-1)?.message).toContain("begin with a dot stay hidden");
    expect(ui.queryByRole("textbox")).toBeNull();
  });

  it("a_missing_note_left_alone_is_not_made", async () => {
    const { ui, server } = open("[[Later]]");
    fireEvent.click(await ui.findByRole("link", { name: "Later" }));
    await ui.findByRole("textbox", { name: "Text of the new note" });
    fireEvent.click(ui.getByRole("treeitem", { name: "Backpack repair" }));
    await ui.findByText("New strap");
    expect(server.files.size).toBe(3);
  });

  it("a_viewer_is_told_that_there_is_no_such_note", async () => {
    const server = filled();
    server.books[0] = { id: BOOK, name: "House", own: false, shared: true, can_edit: false };
    server.books.push({ id: folderId(9), name: "Mine", own: true, shared: false, can_edit: true });
    const { ui, calls } = open("[[Later]]", server);
    fireEvent.click(await ui.findByRole("link", { name: "Later" }));
    expect(calls.toast.at(-1)?.message).toBe("There is no note called Later here.");
    expect(ui.queryByRole("textbox")).toBeNull();
  });
});

describe("Linked from", () => {
  it("linked_from_opens_the_other_note", async () => {
    const server = filled();
    server.linked.set(GARDEN, [PACKING]);
    const { ui, el, calls } = open("Beans in May", server);
    const list = await ui.findByRole("region", { name: "Linked from" });
    expect(list.textContent).toContain("Trips");
    expect(await axeViolations(el)).toEqual([]);
    fireEvent.click(await ui.findByRole("link", { name: "Packing list" }));
    expect(await ui.findByText("Shoes and a map")).toBeTruthy();
    expect(calls.navigate.at(-1)?.path).toContain(PACKING);
  });

  it("an_empty_list_takes_no_room", async () => {
    const { ui, server } = open("Beans in May");
    await ui.findByText("Beans in May");
    await waitFor(() => {
      expect(server.log.some((line) => line.endsWith("/note-links"))).toBe(true);
    });
    expect(ui.queryByText("Linked from")).toBeNull();
  });

  it("a_failure_leaves_the_note_as_it_is", async () => {
    const server = filled();
    server.fail = (_, path) =>
      path.endsWith("/note-links") ? new Response(null, { status: 500 }) : undefined;
    const { ui } = open("Beans in May", server);
    expect(await ui.findByText("Beans in May")).toBeTruthy();
    expect(ui.queryByRole("alert")).toBeNull();
  });
});

describe("Suggestions", () => {
  async function edit(text = "") {
    const app = open("Beans");
    fireEvent.click(await app.ui.findByRole("button", { name: "Edit" }));
    const area = await app.ui.findByRole<HTMLTextAreaElement>("textbox", { name: "Text of Garden" });
    const type = (value: string, caret = value.length): void => {
      area.value = value;
      area.setSelectionRange(caret, caret);
      fireEvent.input(area);
    };
    if (text) type(text);
    const offered = (): string[] =>
      app.ui.queryAllByRole("option").map((option) => option.textContent.trim());
    return { ...app, area, type, offered };
  }

  it("suggestions_follow_typing", async () => {
    const { type, offered, el } = await edit();
    type("See [[");
    await waitFor(() => {
      expect(offered()).toHaveLength(3);
    });
    type("See [[pa");
    await waitFor(() => {
      expect(offered().map((name) => name.replace(/\s+/g, " "))).toEqual(["Packing list Trips", "Backpack repair"]);
    });
    expect(await axeViolations(el)).toEqual([]);
    type("See [[pa]] and more");
    await waitFor(() => {
      expect(offered()).toEqual([]);
    });
  });

  it("enter_puts_the_name_in", async () => {
    const { area, offered } = await edit("See [[pa");
    await waitFor(() => {
      expect(offered()).toHaveLength(2);
    });
    fireEvent.keyDown(area, { key: "ArrowDown" });
    fireEvent.keyDown(area, { key: "Enter" });
    expect(area.value).toBe("See [[Backpack repair]]");
    expect(area.selectionStart).toBe(area.value.length);
    await waitFor(() => {
      expect(offered()).toEqual([]);
    });
  });

  it("escape_keeps_the_text", async () => {
    const { area, type, offered } = await edit("See [[pa");
    await waitFor(() => {
      expect(offered()).toHaveLength(2);
    });
    fireEvent.keyDown(area, { key: "Escape" });
    type("See [[pac");
    expect(offered()).toEqual([]);
    expect(area.value).toBe("See [[pac");
  });
});

describe("What a name means", () => {
  const entry = (n: number, name: string, parent: string, kind: "file" | "folder" = "file") => ({
    id: kind === "file" ? fileId(n) : folderId(n),
    name,
    parent,
    kind,
    modified_at: "",
  });
  const tree = new Tree(BOOK, [
    entry(2, "Trips", BOOK, "folder"),
    entry(3, "2026", TRIPS, "folder"),
    entry(1, "Plan.md", folderId(3)),
    entry(4, "Plan.md", TRIPS),
    entry(5, "plan.markdown", folderId(3)),
    entry(6, "Straße.md", BOOK),
  ]);

  it("the_same_folder_then_the_shortest_path", () => {
    expect(tree.resolve("plan", BOOK)?.id).toBe(fileId(4));
    expect(tree.resolve("plan", folderId(3))?.parent).toBe(folderId(3));
    expect(tree.resolve("2026/Plan", BOOK)?.id).toBe(fileId(1));
    expect(tree.resolve("STRASSE.md", TRIPS)?.id).toBe(fileId(6));
    expect(tree.resolve("House/Plan", BOOK)).toBeUndefined();
  });

  it("a_suggested_name_leads_to_its_note", () => {
    const deep = tree.get(fileId(1));
    if (!deep) throw new Error("no note");
    expect(tree.nameFor(deep, BOOK)).toBe("2026/Plan");
    expect(tree.nameFor(deep, folderId(3))).toBe("Plan");
  });

  it("only_names_a_link_can_hold_are_offered", () => {
    const names = [
      "Plain", "Dots... and, commas; (yes)", "snake_case_name", "It's 50% & more", "Year 2026-27", "Ärger",
      "C# notes", "a|b", "[draft]", "a]b", "back\\slash", "`code`", "a *b* c", "_x_", "~~old~~", "<b>", "sam@example.com",
      "www.example.com", "a &amp; b",
    ];
    const odd = new Tree(BOOK, [
      ...names.map((name, at) => entry(10 + at, `${name}.md`, BOOK)),
      entry(90, "Trips #1", BOOK, "folder"),
      entry(91, "Plain.md", folderId(90)),
    ]);
    const offered = odd.offers("", BOOK, 100).map(({ name }) => name);
    expect(new Set(offered)).toEqual(new Set(names.slice(0, 6)));
    for (const name of offered)
      expect(parseNote(`[[${name}]]`)).toEqual([{ is: "p", parts: [{ is: "note", link: { name } }] }]);
  });
});
