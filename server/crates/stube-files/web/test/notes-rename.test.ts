import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import type { Notebook } from "../src/notes/api.ts";
import { axeViolations } from "./axe.ts";
import { fileId } from "./fixtures.ts";
import {
  type NotesServer,
  filled,
  notePath,
  openNotes,
} from "./notes-server.ts";
import { parseInPage } from "./parse-in-page.ts";

const PACKING = fileId(10);
const GARDEN = fileId(11);
const BACKPACK = fileId(12);
beforeAll(async () => {
  await parseInPage();
  await import("../src/notes/Notes.svelte");
});
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

async function ask(server: NotesServer, name: string) {
  const app = openNotes(server, notePath(GARDEN));
  cleanup.push(() => app.unmount());
  fireEvent.click(await app.ui.findByRole("button", { name: "Rename" }));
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

  it("a_taken_name_keeps_the_question_open", async () => {
    const { ui, field, send } = await ask(filled(), "Backpack repair");
    send();
    expect(await ui.findByText("The name is taken")).toBeTruthy();
    expect(field).toHaveProperty("value", "Backpack repair");
    expect(ui.getByRole("heading", { name: "Garden", level: 1 })).toBeTruthy();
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
});
