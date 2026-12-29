import { fireEvent, waitFor } from "@testing-library/dom";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { pathId } from "../src/api.ts";
import { axeViolations } from "./axe.ts";
import { fileId, folderId, problem } from "./fixtures.ts";
import {
  BOOK,
  HOME,
  type NotesServer,
  filled,
  notePath,
  notesServer,
  openNotes,
} from "./notes-server.ts";

const GARDEN = fileId(11);
const HOUSE = folderId(9);
beforeAll(async () => {
  await import("../src/notes/Notes.svelte");
});
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});

function open(server: NotesServer = filled(), path = "/") {
  const app = openNotes(server, path);
  cleanup.push(() => app.unmount());
  const names = (): string[] =>
    [...app.el.querySelectorAll('[role="treeitem"] .name')].map(
      (row) => row.textContent,
    );
  const named = (name: string) =>
    [...server.files.values()].filter((file) => file.name === name);
  return { ...app, server, names, named };
}

async function write(server?: NotesServer) {
  const app = open(server);
  await app.ui.findByRole("tree");
  fireEvent.click(app.ui.getByRole("button", { name: "New note" }));
  const area = await app.ui.findByRole<HTMLTextAreaElement>("textbox", {
    name: "Text of the new note",
  });
  const type = (value: string): void => {
    fireEvent.input(area, { target: { value } });
  };
  return { ...app, area, type };
}

describe("A new note", () => {
  it("done_saves_it_under_its_first_line", async () => {
    const { ui, el, type, area, named, names, calls } = await write();
    expect(document.activeElement).toBe(area);
    expect(
      ui.getAllByText("Only you can see this notebook").length,
    ).toBeGreaterThan(1);
    expect(await axeViolations(el)).toEqual([]);
    type("# Shopping\n\n- Milk");
    fireEvent.click(ui.getByRole("button", { name: "Done" }));
    expect(await ui.findByRole("heading", { name: "Shopping" })).toBeTruthy();
    await waitFor(() => {
      expect(names()).toContain("Shopping");
    });
    expect(named("Shopping.md")).toMatchObject([
      { parent: BOOK, text: "# Shopping\n\n- Milk" },
    ]);
    expect(calls.navigate.at(-1)?.path).toContain("/note/");
  });

  it("writing_goes_on_after_a_save", async () => {
    const { ui, type, area, named } = await write();
    type("Plans");
    fireEvent.keyDown(area, { key: "s", ctrlKey: true });
    await ui.findByRole("treeitem", { name: "Plans" });
    expect(area.isConnected).toBe(true);
    type("Plans\n\nand more");
    fireEvent.click(ui.getByRole("treeitem", { name: "Garden" }));
    await ui.findByText("Beans in May");
    await waitFor(() => {
      expect(named("Plans.md")).toMatchObject([
        { text: "Plans\n\nand more", version: 2 },
      ]);
    });
  });

  it("leaving_saves_it_and_opens_the_other_note", async () => {
    const { ui, type, named, names } = await write();
    type("Ideas");
    fireEvent.click(ui.getByRole("treeitem", { name: "Garden" }));
    await ui.findByText("Beans in May");
    await waitFor(() => {
      expect(names()).toContain("Ideas");
    });
    expect(named("Ideas.md")).toHaveLength(1);
    expect(ui.getByText("Beans in May")).toBeTruthy();
  });

  it("an_empty_note_leaves_nothing", async () => {
    const { ui, type, server, close } = await write();
    type("  \n");
    fireEvent.click(ui.getByRole("button", { name: "Done" }));
    expect(
      await ui.findByRole("heading", { name: "Choose a note" }),
    ).toBeTruthy();
    expect(await close()).toBe(true);
    expect(server.log.filter((line) => line.endsWith("/files"))).toEqual([]);
  });

  it("a_taken_name_gets_a_number", async () => {
    const { ui, type, named } = await write();
    type("Garden");
    fireEvent.click(ui.getByRole("button", { name: "Done" }));
    expect(await ui.findByRole("heading", { name: "Garden (1)" })).toBeTruthy();
    expect(named("Garden.md")).toMatchObject([{ text: "Beans in May" }]);
  });

  it("a_retry_makes_no_second_note", async () => {
    const server = filled();
    const keys: (string | null)[] = [];
    const { api } = server;
    let lose = true;
    server.api = {
      ...server.api,
      fetch: async (path, init) => {
        const response = await api.fetch(path, init);
        if (path !== "/api/files/v1/files") return response;
        keys.push(new Headers(init?.headers).get("Idempotency-Key"));
        if (!lose) return response;
        lose = false;
        throw new TypeError("network");
      },
    };
    const { ui, type } = await write(server);
    type("Once");
    fireEvent.click(ui.getByRole("button", { name: "Done" }));
    fireEvent.click(await ui.findByRole("button", { name: "Save note" }));
    await waitFor(() => {
      expect(keys).toHaveLength(2);
    });
    expect(keys[0]).toBeTruthy();
    expect(keys[1]).toBe(keys[0]);
  });

  it("a_refused_create_keeps_the_text", async () => {
    const server = filled();
    const { ui, type, calls } = await write(server);
    server.fail = (method, path) =>
      method === "POST" && path.endsWith("/files")
        ? problem(404, "urn:stube:problem:not-found")
        : undefined;
    type("Secret plan");
    fireEvent.click(ui.getByRole("treeitem", { name: "Garden" }));
    await ui.findByText("Beans in May");
    await waitFor(() => {
      expect(calls.toast.at(-1)?.message).toContain("New note opens it again");
    });
    fireEvent.click(ui.getByRole("button", { name: "New note" }));
    expect(await ui.findByDisplayValue("Secret plan")).toBeTruthy();
    expect([...server.files.values()]).toHaveLength(3);
  });

  /** Notes, and a notebook that others see too. */
  function withHouse(): NotesServer {
    const server = filled();
    server.books.push({
      id: HOUSE,
      name: "House",
      own: false,
      shared: true,
      can_edit: true,
    });
    server.folders.set(HOUSE, { name: "House", parent: folderId(90) });
    server.files.set(fileId(30), {
      name: "Roof.md",
      parent: HOUSE,
      text: "New tiles",
      version: 1,
    });
    return server;
  }
  async function change(
    ui: Awaited<ReturnType<typeof write>>["ui"],
    to: string,
  ): Promise<void> {
    fireEvent.click(
      await ui.findByRole("menuitem", { name: to, hidden: true }),
    );
    await ui.findByRole("button", { name: to });
  }

  it("an_unsaved_note_waits_in_its_own_notebook", async () => {
    const server = withHouse();
    const { ui, type, named, calls } = await write(server);
    server.fail = (method, path) =>
      method === "POST" && path.endsWith("/files")
        ? problem(503, "urn:stube:problem:unavailable")
        : undefined;
    type("Secret plan");
    await change(ui, "House");
    await waitFor(() => {
      expect(calls.toast.length).toBeGreaterThan(0);
    });
    server.fail = undefined;
    fireEvent.click(await ui.findByRole("button", { name: "New note" }));
    const area = await ui.findByRole("textbox", {
      name: "Text of the new note",
    });
    expect(area).toHaveProperty("value", "");
    await change(ui, "Notes");
    await ui.findByRole("treeitem", { name: "Garden" });
    fireEvent.click(ui.getByRole("button", { name: "New note" }));
    expect(await ui.findByDisplayValue("Secret plan")).toBeTruthy();
    fireEvent.click(ui.getByRole("button", { name: "Save note" }));
    await waitFor(() => {
      expect(named("Secret plan.md")).toMatchObject([{ parent: BOOK }]);
    });
  });

  it("a_note_started_in_a_removed_notebook_is_saved_in_its_folder", async () => {
    const server = withHouse();
    const { ui, type, named } = await write(server);
    type("Secret plan");
    fireEvent.click(
      await ui.findByRole("menuitem", {
        name: /Remove this notebook/,
        hidden: true,
      }),
    );
    fireEvent.click(await ui.findByRole("button", { name: "Remove notebook" }));
    expect(await ui.findByRole("button", { name: "House" })).toBeTruthy();
    await waitFor(() => {
      expect(named("Secret plan.md")).toMatchObject([{ parent: BOOK }]);
    });
  });

  it("a_note_whose_notebook_is_gone_can_go_home", async () => {
    const server = withHouse();
    server.books.reverse();
    const { ui, type, named, calls } = await write(server);
    type("For the house");
    // The others stop sharing it.
    server.books.shift();
    server.fail = (method, path) =>
      path.includes(pathId(HOUSE)) ||
      (method === "POST" && path.endsWith("/files"))
        ? problem(404, "urn:stube:problem:not-found")
        : undefined;
    document.dispatchEvent(new Event("visibilitychange"));
    expect(
      await ui.findByText(/You can no longer open this notebook/),
    ).toBeTruthy();
    await change(ui, "Notes");
    // Leaving sends the text. Until that is refused, it could still arrive.
    await waitFor(() => {
      expect(calls.toast.at(-1)?.message).toContain("Your text is still here");
    });
    server.fail = undefined;
    fireEvent.click(await ui.findByRole("button", { name: "Show the text" }));
    expect(await ui.findByDisplayValue("For the house")).toBeTruthy();
    fireEvent.click(ui.getByRole("button", { name: "Save a copy in my Home" }));
    await waitFor(() => {
      expect(named("For the house.md")).toHaveLength(1);
    });
    const [saved] = named("For the house.md");
    expect(server.folders.get(saved?.parent ?? "")).toEqual({
      name: "Notes",
      parent: HOME,
    });
    await waitFor(() => {
      expect(ui.queryByRole("button", { name: "Show the text" })).toBeNull();
    });
  });

  it("two_new_notes_in_a_row_stay_apart", async () => {
    const { ui, type, named } = await write();
    type("One");
    fireEvent.click(ui.getByRole("treeitem", { name: "Garden" }));
    fireEvent.click(await ui.findByRole("button", { name: "New note" }));
    const next = await ui.findByRole("textbox", {
      name: "Text of the new note",
    });
    fireEvent.input(next, { target: { value: "Two" } });
    fireEvent.click(ui.getByRole("button", { name: "Done" }));
    await ui.findByRole("heading", { name: "Two" });
    expect(named("One.md")).toMatchObject([{ text: "One" }]);
    expect(named("Two.md")).toMatchObject([{ text: "Two" }]);
  });

  it("a_viewer_gets_no_new_note", async () => {
    const server = filled();
    server.books[0] = {
      id: BOOK,
      name: "House",
      own: false,
      shared: true,
      can_edit: false,
    };
    server.books.push({
      id: folderId(9),
      name: "Mine",
      own: true,
      shared: false,
      can_edit: true,
    });
    const { ui } = open(server, notePath(GARDEN));
    await ui.findByText("Beans in May");
    expect(ui.queryByRole("button", { name: "New note" })).toBeNull();
  });
});

describe("More notebooks", () => {
  async function menu(server: NotesServer, item: RegExp) {
    const app = open(server);
    await app.ui.findByRole("tree");
    fireEvent.click(
      await app.ui.findByRole("menuitem", { name: item, hidden: true }),
    );
    return app;
  }

  it("a_new_notebook_opens", async () => {
    const { ui, server } = await menu(filled(), /New notebook/);
    fireEvent.input(await ui.findByRole("textbox", { name: "Name" }), {
      target: { value: "Work" },
    });
    fireEvent.click(ui.getByRole("button", { name: "Create" }));
    expect(
      await ui.findByRole("heading", { name: "Write your first note" }),
    ).toBeTruthy();
    expect(ui.getByRole("button", { name: "Work" })).toBeTruthy();
    expect(server.books.map((book) => book.name)).toEqual(["Notes", "Work"]);
  });

  it("a_folder_can_be_chosen", async () => {
    const server = filled();
    const recipes = folderId(30);
    server.folders.set(recipes, { name: "Recipes", parent: folderId(100) });
    const { ui } = await menu(server, /Use a folder/);
    const use = await ui.findByRole("button", { name: "Use this folder" });
    expect(use).toHaveProperty("disabled", true);
    fireEvent.click(await ui.findByRole("button", { name: /Recipes/ }));
    await waitFor(() => {
      expect(use).toHaveProperty("disabled", false);
    });
    fireEvent.click(use);
    expect(await ui.findByRole("button", { name: "Recipes" })).toBeTruthy();
    expect(server.books.at(-1)?.id).toBe(recipes);
  });

  it("sharing_opens_the_panel_for_the_folder", async () => {
    const { ui, server } = await menu(filled(), /Share this notebook/);
    expect(await ui.findByRole("dialog", { name: "Share Notes" })).toBeTruthy();
    await waitFor(() => {
      expect(
        server.log.some(
          (line) =>
            line.includes("/shares") && line.includes(encodeURIComponent(BOOK)),
        ),
      ).toBe(true);
    });
  });

  it("removing_keeps_the_files", async () => {
    const server = filled();
    server.books.push({
      id: folderId(9),
      name: "Work",
      own: true,
      shared: false,
      can_edit: true,
    });
    const { ui } = await menu(server, /Remove this notebook/);
    expect(await ui.findByText(/all its notes stay in Files/)).toBeTruthy();
    fireEvent.click(ui.getByRole("button", { name: "Remove notebook" }));
    expect(await ui.findByRole("button", { name: "Work" })).toBeTruthy();
    expect(server.files.size).toBe(3);
    expect(server.log.filter((line) => line.startsWith("DELETE"))).toHaveLength(
      1,
    );
  });

  it("a_notebook_of_someone_else_cannot_be_removed_by_a_viewer", async () => {
    const server = notesServer();
    server.books.push({
      id: BOOK,
      name: "House",
      own: false,
      shared: true,
      can_edit: false,
    });
    server.books.push({
      id: folderId(9),
      name: "Mine",
      own: true,
      shared: false,
      can_edit: true,
    });
    const { ui } = open(server);
    fireEvent.click(await ui.findByRole("button", { name: "House" }));
    expect(
      await ui.findByRole("menuitem", { name: /New notebook/, hidden: true }),
    ).toBeTruthy();
    expect(
      ui.queryByRole("menuitem", { name: /Remove/, hidden: true }),
    ).toBeNull();
  });
});
