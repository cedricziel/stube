import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { axeViolations } from "./axe.ts";
import { fileId, folderId, problem } from "./fixtures.ts";
import {
  type NotesServer,
  BOOK,
  filled,
  notePath,
  openNotes,
} from "./notes-server.ts";
import { parseInPage } from "./parse-in-page.ts";
import { textOf, write } from "./writing.ts";

const PACKING = fileId(10);
const GARDEN = fileId(11);
const BACKPACK = fileId(12);
const TRIPS = folderId(2);
const UNDO = { name: "Undo" };
const cleanup: (() => unknown)[] = [];
// The first page and the first look of axe cost a multiple of the next ones, so they come before the tests.
beforeAll(async () => {
  await parseInPage();
  const { el, ask, choose } = open(linked());
  await ask();
  await choose("Trips");
  await axeViolations(el);
  await clear();
}, 60_000);
afterEach(clear);
async function clear(): Promise<void> {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
}

function open(server: NotesServer, note = GARDEN) {
  const app = openNotes(server, notePath(note));
  cleanup.push(() => app.unmount());
  const { ui } = app;
  /** Opens the question; the text on the page is saved by then. */
  const ask = async (): Promise<HTMLElement> => {
    fireEvent.click(
      await ui.findByRole("menuitem", { name: "Move", hidden: true }),
    );
    return ui.findByRole("dialog", { name: "Move note" });
  };
  const choose = async (folder: string): Promise<void> => {
    fireEvent.click(ui.getByRole("combobox", { name: "Folder" }));
    fireEvent.click(await ui.findByRole("option", { name: folder }));
  };
  const send = (name = "Move"): void => {
    fireEvent.click(ui.getByRole("button", { name }));
  };
  return { ...app, ask, choose, send };
}
/** A note that links to Garden, and one whose links stay. */
function linked(): NotesServer {
  const server = filled();
  server.linked.set(GARDEN, [PACKING, BACKPACK]);
  server.kept.add(BACKPACK);
  return server;
}
const parentOf = (server: NotesServer, id = GARDEN): string | undefined =>
  server.files.get(id)?.parent;

describe("Moving a note", () => {
  it("the_question_names_the_notes_that_stay", async () => {
    const server = linked();
    const { ui, el, ask, choose } = open(server);
    const dialog = await ask();
    await choose("Trips");
    await ui.findByText(
      "Links in 1 note will change, so that they still work.",
    );
    expect(ui.getByText("Links in these notes may stop working:")).toBeTruthy();
    const names = [...dialog.querySelectorAll("li")].map((one) =>
      one.textContent.trim(),
    );
    expect(names).toEqual(["Backpack repair"]);
    expect(parentOf(server)).toBe(BOOK);
    expect(await axeViolations(el)).toEqual([]);
  });

  it("a_moved_note_comes_back_with_undo", async () => {
    const server = linked();
    const { ui, el, ask, choose, send } = open(server);
    await ask();
    await choose("Trips");
    send();
    const undo = await ui.findByRole("button", UNDO);
    expect(
      ui.getByText(/^Garden is in Trips now\. Links in 1 note changed\./),
    ).toBeTruthy();
    expect(parentOf(server)).toBe(TRIPS);
    await waitFor(() => {
      expect(document.activeElement).toBe(undo);
    });
    await waitFor(() => {
      expect(
        ui.getByRole("treeitem", { name: "Garden" }).getAttribute("aria-level"),
      ).toBe("2");
    });
    expect(await axeViolations(el)).toEqual([]);

    fireEvent.click(undo);
    await waitFor(() => {
      expect(ui.queryByRole("button", UNDO)).toBeNull();
    });
    expect(parentOf(server)).toBe(BOOK);
    expect(server.undone).toEqual([{ id: PACKING, version: 2 }]);
    await waitFor(() => {
      expect(
        ui.getByRole("treeitem", { name: "Garden" }).getAttribute("aria-level"),
      ).toBe("1");
    });
  });

  it("only_folders_of_the_notebook_are_offered", async () => {
    const server = filled();
    server.folders.set(folderId(3), { name: "2026", parent: TRIPS });
    server.folders.set(folderId(4), { name: "Taxes", parent: folderId(100) });
    const { ui, ask } = open(server, PACKING);
    await ask();
    fireEvent.click(ui.getByRole("combobox", { name: "Folder" }));
    const names = (await ui.findAllByRole("option")).map((one) =>
      one.textContent.trim(),
    );
    expect(names).toEqual(["Notes", "Trips / 2026"]);
  });

  it("who_may_only_view_cannot_move", async () => {
    const server = filled();
    server.books.splice(
      0,
      1,
      ...server.books.map((one) => ({ ...one, can_edit: false })),
    );
    const { ui } = open(server);
    await ui.findByText("Beans in May");
    expect(
      ui.queryByRole("menuitem", { name: "Move", hidden: true }),
    ).toBeNull();
  });

  it("a_notebook_without_folders_says_so", async () => {
    const server = filled();
    server.folders.clear();
    server.files.delete(PACKING);
    const { ui, ask } = open(server);
    await ask();
    expect(
      ui.getByText(
        "This notebook has no other folder. You can add one in Files.",
      ),
    ).toBeTruthy();
    expect(ui.queryByRole("combobox", { name: "Folder" })).toBeNull();
  });

  it("text_typed_last_moves_with_the_note", async () => {
    const server = filled();
    const { ui, ask, choose, send } = open(server);
    const page = await ui.findByRole("textbox", { name: "Text of Garden" });
    write(page, "Beans in May, peas in June");
    await ask();
    expect(server.files.get(GARDEN)?.text).toBe("Beans in May, peas in June");
    await choose("Trips");
    send();
    fireEvent.click(await ui.findByRole("button", UNDO));
    await waitFor(() => {
      expect(parentOf(server)).toBe(BOOK);
    });
    expect(textOf(ui.getByRole("textbox", { name: "Text of Garden" }))).toBe(
      "Beans in May, peas in June",
    );
  });

  it("text_typed_after_the_move_is_saved_before_undo", async () => {
    const server = filled();
    const { ui, ask, choose, send } = open(server);
    await ask();
    await choose("Trips");
    send();
    const undo = await ui.findByRole("button", UNDO);
    write(ui.getByRole("textbox", { name: "Text of Garden" }), "Peas");
    fireEvent.click(undo);
    await waitFor(() => {
      expect(parentOf(server)).toBe(BOOK);
    });
    expect(server.files.get(GARDEN)?.text).toBe("Peas");
  });

  it("text_that_cannot_be_saved_stops_undo", async () => {
    const server = filled();
    const { ui, ask, choose, send, calls } = open(server);
    await ask();
    await choose("Trips");
    send();
    const undo = await ui.findByRole("button", UNDO);
    server.fail = (method, path) =>
      method === "PUT" && path.endsWith("/content")
        ? problem(403, "urn:stube:problem:forbidden", "Not allowed")
        : undefined;
    const page = ui.getByRole("textbox", { name: "Text of Garden" });
    write(page, "Peas");
    fireEvent.click(undo);
    await waitFor(() => {
      expect(calls.toast.at(-1)?.message).toBe(
        "Garden is still in Trips, because some text is not saved yet.",
      );
    });
    expect(parentOf(server)).toBe(TRIPS);
    expect(textOf(page)).toBe("Peas");
  });

  it("too_many_links_offer_to_move_only_the_note", async () => {
    const server = linked();
    server.most = 1;
    const { ui, ask, choose, send } = open(server);
    await ask();
    await choose("Trips");
    await ui.findByText(
      "Links in 2 notes would have to change, too many for one move. They may stop working.",
    );
    send("Move only the note");
    fireEvent.click(await ui.findByRole("button", UNDO));
    await waitFor(() => {
      expect(parentOf(server)).toBe(BOOK);
    });
  });

  it("a_person_who_sees_only_a_part_is_told", async () => {
    const server = linked();
    server.whole = false;
    const { ui, ask, choose } = open(server);
    await ask();
    await choose("Trips");
    await ui.findByText(
      "Links will not change, because you cannot open the whole notebook.",
    );
  });

  it("a_refusal_is_told_and_asked_again_with_a_new_key", async () => {
    const server = filled();
    const keys: (string | null)[] = [];
    let refuse = true;
    server.fail = (_, path, init) => {
      if (
        !path.endsWith("/note-move") ||
        (init.body as string).includes("dry_run")
      )
        return undefined;
      keys.push(new Headers(init.headers).get("idempotency-key"));
      return refuse
        ? problem(409, "urn:stube:problem:conflict", "The name is taken")
        : undefined;
    };
    const { ui, ask, choose, send } = open(server);
    await ask();
    await choose("Trips");
    send();
    await ui.findByText("The name is taken");
    expect(parentOf(server)).toBe(BOOK);
    refuse = false;
    send();
    await ui.findByRole("button", UNDO);
    expect(new Set(keys).size).toBe(2);
  });

  it("a_question_closed_too_early_still_offers_undo", async () => {
    const server = filled();
    const { ui, ask, choose, send } = open(server);
    await ask();
    await choose("Trips");
    let answer = (): void => undefined;
    const waits = new Promise<void>((go) => (answer = go));
    const api = { ...server.api };
    Object.assign(server.api, {
      fetch: async (path: string, init?: RequestInit) => {
        if (path.endsWith("/note-move")) await waits;
        return api.fetch(path, init);
      },
    });
    send();
    send("Cancel");
    answer();
    await ui.findByRole("button", UNDO);
    expect(parentOf(server)).toBe(TRIPS);
  });

  it("an_undo_that_is_refused_says_where_the_note_is", async () => {
    const server = filled();
    const { ui, ask, choose, send, calls } = open(server);
    await ask();
    await choose("Trips");
    send();
    const undo = await ui.findByRole("button", UNDO);
    server.fail = (_, path) =>
      path.endsWith("/note-move")
        ? problem(409, "urn:stube:problem:conflict", "The name is taken")
        : undefined;
    fireEvent.click(undo);
    await waitFor(() => {
      expect(calls.toast.at(-1)?.message).toBe(
        "Garden is still in Trips. The name is taken",
      );
    });
    expect(ui.getByRole("button", UNDO)).toBeTruthy();
  });
});
