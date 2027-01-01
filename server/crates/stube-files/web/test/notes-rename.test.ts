import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import type { Notebook } from "../src/notes/api.ts";
import { axeViolations } from "./axe.ts";
import { fileId, problem } from "./fixtures.ts";
import {
  type NotesServer,
  filled,
  notePath,
  openNotes,
} from "./notes-server.ts";
import { parseInPage } from "./parse-in-page.ts";
import { saveNow, textOf, write } from "./writing.ts";

const PACKING = fileId(10);
const GARDEN = fileId(11);
const BACKPACK = fileId(12);
beforeAll(parseInPage);
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

async function ask(server: NotesServer, name: string) {
  const app = openNotes(server, notePath(GARDEN));
  cleanup.push(() => app.unmount());
  fireEvent.click(
    await app.ui.findByRole("menuitem", { name: "Rename", hidden: true }),
  );
  const dialog = await app.ui.findByRole("dialog", { name: "Rename note" });
  const field = await app.ui.findByRole("textbox", { name: "Name" });
  expect(field).toHaveProperty("value", "Garden");
  fireEvent.input(field, { target: { value: name } });
  const send = () => fireEvent.submit(field.closest("form") as HTMLElement);
  return { ...app, dialog, field, send };
}

function share(server: NotesServer, how: Partial<Notebook>): void {
  server.books.splice(0, 1, ...server.books.map((one) => ({ ...one, ...how })));
}

const renames = (server: NotesServer) =>
  server.log.filter((line) => line.endsWith("/note-rename"));

describe("Renaming a note", () => {
  it("the_question_says_how_many", async () => {
    const server = filled();
    server.linked.set(GARDEN, [PACKING, BACKPACK]);
    server.kept.add(BACKPACK);
    const { ui, el, field, send, calls } = await ask(server, "Vegetables");
    const said =
      "1 note links here and will get the new name. 1 note keeps the old name in its links.";
    const help = await ui.findByText(said);
    expect(field.getAttribute("aria-describedby")).toContain(help.id);
    expect(server.files.get(GARDEN)?.name).toBe("Garden.md");
    expect(await axeViolations(el)).toEqual([]);
    send();
    expect(
      await ui.findByRole("heading", { name: "Vegetables", level: 1 }),
    ).toBeTruthy();
    expect(calls.toast.at(-1)?.message).toBe(
      "Renamed to Vegetables. 1 note now links to the new name. 1 note keeps the old name in its links.",
    );
  });

  it("a_shared_notebook_says_that_others_notes_change", async () => {
    const server = filled();
    share(server, { shared: true });
    server.linked.set(GARDEN, [PACKING, BACKPACK]);
    const { ui } = await ask(server, "Vegetables");
    expect(
      await ui.findByText(
        "2 notes link here and will get the new name, also those of other people.",
      ),
    ).toBeTruthy();
  });

  it("a_person_who_sees_only_a_part_is_told", async () => {
    const server = filled();
    server.linked.set(GARDEN, [PACKING]);
    server.whole = false;
    const { ui, send, calls } = await ask(server, "Vegetables");
    await ui.findByText(
      "Links to this note will not change, because you cannot open the whole notebook.",
    );
    send();
    await ui.findByRole("heading", { name: "Vegetables", level: 1 });
    expect(calls.toast.at(-1)?.message).toBe(
      "Renamed to Vegetables. Links to this note did not change, because you cannot open the whole notebook.",
    );
  });

  it("too_many_links_offer_to_rename_only_the_note", async () => {
    const server = filled();
    server.linked.set(GARDEN, [PACKING, BACKPACK]);
    server.most = 1;
    const { ui, el, send, calls } = await ask(server, "Vegetables");
    await ui.findByText(
      "2 notes link here, too many to change. Links to the old name in 2 notes will stop working.",
    );
    expect(
      ui.getByRole("button", { name: "Rename only the note" }),
    ).toBeTruthy();
    expect(await axeViolations(el)).toEqual([]);
    send();
    await ui.findByRole("heading", { name: "Vegetables", level: 1 });
    expect(calls.toast.at(-1)?.message).toBe(
      "Renamed to Vegetables. Links to the old name in 2 notes no longer work.",
    );
  });

  it("too_many_links_are_told_before_the_count_is_there", async () => {
    const server = filled();
    server.linked.set(GARDEN, [PACKING, BACKPACK]);
    server.most = 1;
    const { ui, send } = await ask(server, "Vegetables");
    send();
    await ui.findByText("Too many notes link to this note");
    await ui.findByRole("button", { name: "Rename only the note" });
    expect(server.files.get(GARDEN)?.name).toBe("Garden.md");
    send();
    await ui.findByRole("heading", { name: "Vegetables", level: 1 });
  });

  it("a_taken_name_keeps_the_question_open", async () => {
    const { ui, field, send } = await ask(filled(), "Backpack repair");
    send();
    expect(await ui.findByText("The name is taken")).toBeTruthy();
    expect(field).toHaveProperty("value", "Backpack repair");
    expect(ui.getByRole("heading", { name: "Garden", level: 1 })).toBeTruthy();
  });

  it("a_rename_that_fails_is_told_and_can_be_sent_again", async () => {
    const server = filled();
    server.linked.set(GARDEN, [PACKING]);
    server.fail = (_, path) =>
      path.endsWith("/note-rename")
        ? problem(
            507,
            "urn:stube:problem:insufficient-storage",
            "Insufficient storage",
          )
        : undefined;
    const { ui, field, send, calls } = await ask(server, "Vegetables");
    send();
    expect(await ui.findByText("Insufficient storage")).toBeTruthy();
    expect(field).toHaveProperty("value", "Vegetables");
    expect(server.files.get(GARDEN)?.name).toBe("Garden.md");
    expect(calls.toast).toEqual([]);
    server.fail = undefined;
    send();
    await ui.findByRole("heading", { name: "Vegetables", level: 1 });
  });

  it("the_same_name_sends_nothing", async () => {
    const server = filled();
    const { ui, send } = await ask(server, " Garden ");
    send();
    await waitFor(() => {
      expect(ui.queryByRole("dialog", { name: "Rename note" })).toBeNull();
    });
    expect(renames(server)).toEqual([]);
  });

  it("a_viewer_cannot_rename", async () => {
    const server = filled();
    share(server, { can_edit: false });
    const app = openNotes(server, notePath(GARDEN));
    cleanup.push(() => app.unmount());
    await app.ui.findByText("Beans in May");
    expect(app.ui.queryByRole("button", { name: "Rename" })).toBeNull();
  });

  it("the_title_is_offered_as_the_name", async () => {
    const server = filled();
    Object.assign(server.files.get(GARDEN) ?? {}, {
      text: "# Backpack: repair?\n\nBeans",
    });
    const app = openNotes(server, notePath(GARDEN));
    cleanup.push(() => app.unmount());
    const { ui } = app;
    const offer = "Name the file “Backpack repair”";
    fireEvent.click(await ui.findByRole("button", { name: "More" }));
    fireEvent.click(
      await ui.findByRole("menuitem", { name: offer, hidden: true }),
    );
    const field = await ui.findByRole("textbox", { name: "Name" });
    expect(field).toHaveProperty("value", "Backpack repair");
    fireEvent.submit(field.closest("form") as HTMLElement);
    expect(await ui.findByText("The name is taken")).toBeTruthy();
    fireEvent.input(field, { target: { value: "Vegetables" } });
    fireEvent.submit(field.closest("form") as HTMLElement);
    await ui.findByText("Vegetables", { selector: ".file" });
    expect(server.files.get(GARDEN)).toMatchObject({
      name: "Vegetables.md",
      text: "# Backpack: repair?\n\nBeans",
    });
  });

  it("what_was_typed_is_saved_before_the_rename", async () => {
    const server = filled();
    server.linked.set(GARDEN, [GARDEN]);
    const app = openNotes(server, notePath(GARDEN));
    cleanup.push(() => app.unmount());
    const { ui } = app;
    const files = server.files.size;
    const note = await ui.findByRole("textbox", { name: "Text of Garden" });
    write(note, "# Vegetables\n\nSee [[Garden]].");
    fireEvent.click(
      await ui.findByRole("menuitem", {
        name: "Name the file “Vegetables”",
        hidden: true,
      }),
    );
    const field = await ui.findByRole("textbox", { name: "Name" });
    expect(server.files.get(GARDEN)?.text).toContain("See [[Garden]].");
    fireEvent.submit(field.closest("form") as HTMLElement);
    await ui.findByText("Vegetables", { selector: ".file" });
    const text = "# Vegetables\n\nSee [[Vegetables]].";
    const now = await ui.findByRole("textbox", { name: "Text of Vegetables" });
    await waitFor(() => {
      expect(textOf(now)).toBe(text);
    });
    write(now, `${text} More`);
    saveNow(now);
    await waitFor(() => {
      expect(server.files.get(GARDEN)?.text).toBe(`${text} More`);
    });
    expect(server.files.size).toBe(files);
  });

  it("a_refused_save_opens_no_rename", async () => {
    const server = filled();
    const app = openNotes(server, notePath(GARDEN));
    cleanup.push(() => app.unmount());
    const { ui } = app;
    write(await ui.findByRole("textbox", { name: "Text of Garden" }), "# Food");
    server.fail = (method) =>
      method === "GET"
        ? undefined
        : problem(507, "urn:stube:problem:insufficient-storage", "Full");
    fireEvent.click(
      await ui.findByRole("menuitem", { name: "Rename", hidden: true }),
    );
    expect(await ui.findByRole("alert")).toBeTruthy();
    expect(ui.queryByRole("dialog", { name: "Rename note" })).toBeNull();
  });

  it("a_plain_first_line_is_the_title_for_readers_too", async () => {
    const server = filled();
    share(server, { can_edit: false });
    Object.assign(server.files.get(GARDEN) ?? {}, { text: "Garden\n\nBeans" });
    const app = openNotes(server, notePath(GARDEN));
    cleanup.push(() => app.unmount());
    await app.ui.findByText("Beans");
    expect(app.ui.getAllByRole("heading", { name: "Garden" })).toHaveLength(1);
  });

  it("a_reader_is_offered_no_name", async () => {
    const server = filled();
    share(server, { can_edit: false });
    const app = openNotes(server, notePath(GARDEN));
    cleanup.push(() => app.unmount());
    const { ui } = app;
    const title = await ui.findByRole("heading", { name: "Garden", level: 1 });
    expect(title.querySelector("button")).toBeNull();
    expect(ui.queryByRole("button", { name: "More" })).toBeNull();
  });
});
