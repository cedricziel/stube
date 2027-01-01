import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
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
import { saveNow, textOf, write } from "./writing.ts";

const PACKING = fileId(10);
const GARDEN = fileId(11);
const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  vi.useRealTimers();
  document.body.replaceChildren();
});

function open(server: NotesServer = filled(), path = "/") {
  const app = openNotes(server, path);
  cleanup.push(() => app.unmount());
  const names = (): string[] =>
    [...app.el.querySelectorAll('[role="treeitem"] .name')].map(
      (row) => row.textContent,
    );
  return { ...app, server, names };
}

/** Gives every element this width, since jsdom does no layout. */
function wide(width: number): void {
  const spy = vi
    .spyOn(HTMLElement.prototype, "clientWidth", "get")
    .mockReturnValue(width);
  cleanup.push(() => {
    spy.mockRestore();
  });
}

const key = (el: Element, name: string, more: KeyboardEventInit = {}): void => {
  fireEvent.keyDown(el, { key: name, ...more });
};

describe("Notes", () => {
  it("the_first_visit_makes_one_notebook", async () => {
    const server = notesServer();
    const first = open(server);
    expect(await first.ui.findByText(/No notes here yet/)).toBeTruthy();
    expect(first.ui.getByRole("button", { name: "Notes" })).toBeTruthy();
    expect(first.ui.getByText("Only you can see this notebook")).toBeTruthy();
    const second = open(server);
    await second.ui.findByText(/No notes here yet/);
    expect(
      server.log.filter((line) => line.startsWith("POST /api/files/")),
    ).toEqual(["POST /api/files/v1/notebooks"]);
    expect(server.books).toHaveLength(1);
  });

  it("shared_notebooks_stay_when_none_of_ones_own_can_be_made", async () => {
    const server = filled();
    server.books[0] = {
      id: BOOK,
      name: "Trips",
      own: false,
      shared: true,
      can_edit: false,
    };
    server.fail = (method) =>
      method === "POST"
        ? problem(403, "urn:stube:problem:forbidden")
        : undefined;
    const { ui } = open(server);
    expect(await ui.findByText("Shared with you")).toBeTruthy();
    expect(await ui.findByRole("treeitem", { name: "Garden" })).toBeTruthy();
  });

  it("folders_and_note_are_side_by_side", async () => {
    wide(900);
    const { ui, el, names, calls } = open();
    const tree = await ui.findByRole("tree");
    expect(names()).toEqual(["Trips", "Backpack repair", "Garden"]);
    expect(await ui.findByText("Choose a note")).toBeTruthy();

    fireEvent.click(ui.getByRole("treeitem", { name: "Trips" }));
    await waitFor(() => {
      expect(names()).toEqual([
        "Trips",
        "Packing list",
        "Backpack repair",
        "Garden",
      ]);
    });
    fireEvent.click(ui.getByRole("treeitem", { name: "Packing list" }));
    expect(await ui.findByText("Shoes and a map")).toBeTruthy();
    expect(ui.getByRole("tree")).toBe(tree);
    expect(ui.queryByRole("button", { name: "Back to the notes" })).toBeNull();
    expect(
      ui
        .getByRole("treeitem", { name: "Packing list" })
        .getAttribute("aria-selected"),
    ).toBe("true");
    expect(calls.navigate).toEqual([
      { path: notePath(PACKING), replace: false },
    ]);
    expect(calls.window).toContainEqual(["setTitle", "Packing list"]);
    expect(await axeViolations(el)).toEqual([]);
  });

  it("an_address_opens_its_note_and_the_folders_above_it", async () => {
    const { ui, names } = open(filled(), notePath(PACKING));
    expect(await ui.findByText("Shoes and a map")).toBeTruthy();
    expect(names()).toContain("Packing list");
  });

  it("the_keyboard_walks_the_folders", async () => {
    const { ui, names } = open();
    const tree = await ui.findByRole("tree");
    key(tree, "ArrowRight");
    await waitFor(() => {
      expect(names()).toContain("Packing list");
    });
    key(tree, "ArrowRight");
    key(tree, "Enter");
    expect(await ui.findByText("Shoes and a map")).toBeTruthy();
    key(tree, "ArrowLeft");
    key(tree, "ArrowLeft");
    await waitFor(() => {
      expect(names()).not.toContain("Packing list");
    });
  });

  it("a_large_notebook_draws_only_what_is_in_view", async () => {
    const server = filled();
    server.page = 700;
    for (let n = 0; n < 2000; n += 1)
      server.files.set(fileId(1000 + n), {
        name: `Note ${String(n)}.md`,
        parent: BOOK,
        text: "",
        version: 1,
      });
    const { ui, names } = open(server);
    const tree = await ui.findByRole("tree");
    expect(names().length).toBeLessThan(60);
    key(tree, "End");
    await waitFor(() => {
      const last = tree.getAttribute("aria-activedescendant") ?? "";
      expect(tree.querySelector(`[id="${last}"]`)?.textContent.trim()).toBe(
        "Note 1999",
      );
    });
  });

  it("a_phone_shows_one_at_a_time", async () => {
    wide(390);
    const { ui, el } = open();
    fireEvent.click(await ui.findByRole("treeitem", { name: "Garden" }));
    expect(await ui.findByText("Beans in May")).toBeTruthy();
    expect(ui.queryByRole("tree")).toBeNull();
    expect(await axeViolations(el)).toEqual([]);
    fireEvent.click(ui.getByRole("button", { name: "Back to the notes" }));
    expect(await ui.findByRole("tree")).toBeTruthy();
    expect(ui.queryByText("Beans in May")).toBeNull();
  });

  it("losing_access_clears_the_window", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const server = filled();
    server.books.push({
      id: folderId(9),
      name: "Diary",
      own: true,
      shared: false,
      can_edit: true,
    });
    const { ui, el, calls } = open(server, notePath(GARDEN));
    await ui.findByText("Beans in May");
    server.books.splice(0, 1);
    await vi.advanceTimersByTimeAsync(30_000);
    expect(await ui.findByText("You can't open this notebook")).toBeTruthy();
    for (const word of ["Beans", "Garden", "Backpack", "Trips"])
      expect(el.textContent).not.toContain(word);
    expect(calls.window.at(-1)).toEqual(["setTitle", "Notes"]);
    fireEvent.click(ui.getByRole("button", { name: "Open Diary" }));
    expect(await ui.findByText(/No notes here yet/)).toBeTruthy();
  });

  it("a_change_elsewhere_shows_by_itself", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const server = filled();
    const { ui, names } = open(server, notePath(GARDEN));
    await ui.findByText("Beans in May");
    const asked = () =>
      server.log.filter((line) => line.endsWith("/notes?limit=1")).length;
    expect(asked()).toBe(0);
    await vi.advanceTimersByTimeAsync(30_000);
    expect(asked()).toBe(1);

    server.files.set(GARDEN, {
      name: "Garden.md",
      parent: BOOK,
      text: "Peas too",
      version: 2,
    });
    server.files.set(fileId(20), {
      name: "Attic.md",
      parent: BOOK,
      text: "",
      version: 1,
    });
    await vi.advanceTimersByTimeAsync(30_000);
    expect(await ui.findByText("Peas too")).toBeTruthy();
    expect(names()).toContain("Attic");
  });

  it("a_remote_change_after_an_own_save_shows_when_own_time_never_changes", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const server = filled();
    const ownTime = "2026-12-02T10:00:01Z";
    const { api } = server;
    const fetch = api.fetch.bind(api);
    let reads = 0;
    server.api = {
      ...api,
      fetch: async (path, init = {}) => {
        const method = (init.method ?? "GET").toUpperCase();
        const url = new URL(path, "http://stube.test");
        if (method === "GET" && url.pathname.endsWith("/content")) reads += 1;
        const response = await fetch(path, init);
        if (server.files.get(GARDEN)?.version !== 2) return response;
        if (method === "PUT" && url.pathname.endsWith("/content")) {
          const data = (await response.clone().json()) as Record<
            string,
            unknown
          >;
          return Response.json(
            { ...data, modified_at: ownTime },
            { status: response.status, headers: response.headers },
          );
        }
        if (method === "GET" && url.pathname.endsWith("/notes")) {
          const data = (await response.clone().json()) as {
            items: { id: string; [key: string]: unknown }[];
          };
          return Response.json(
            {
              ...data,
              items: data.items.map((item) =>
                item.id === GARDEN ? { ...item, modified_at: ownTime } : item,
              ),
            },
            { status: response.status, headers: response.headers },
          );
        }
        return response;
      },
    };
    const { ui } = open(server, notePath(GARDEN));
    const area = await ui.findByRole("textbox", { name: "Text of Garden" });
    await waitFor(() => {
      expect(textOf(area)).toBe("Beans in May");
    });
    expect(reads).toBe(1);
    write(area, "Beans in June");
    saveNow(area);
    await waitFor(() => {
      expect(server.files.get(GARDEN)?.text).toBe("Beans in June");
    });
    expect(await ui.findByText("Saved")).toBeTruthy();
    expect(reads).toBe(1);
    const file = server.files.get(GARDEN);
    if (!file) throw new Error("no note");
    file.text = "Beans in July";
    file.version = 3;
    await vi.advanceTimersByTimeAsync(30_000);
    await waitFor(() => {
      expect(textOf(area)).toBe("Beans in July");
    });
    expect(reads).toBe(2);
  });

  it("a_hidden_page_asks_nothing_until_it_is_seen_again", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const server = filled();
    const { ui } = open(server);
    await ui.findByRole("treeitem", { name: "Garden" });
    const asked = () =>
      server.log.filter((line) => line.endsWith("/notes?limit=1")).length;
    const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
    try {
      await vi.advanceTimersByTimeAsync(90_000);
      expect(asked()).toBe(0);
      hidden.mockReturnValue(false);
      document.dispatchEvent(new Event("visibilitychange"));
      await vi.advanceTimersByTimeAsync(0);
      expect(asked()).toBe(1);
      await vi.advanceTimersByTimeAsync(29_000);
      expect(asked()).toBe(1);
    } finally {
      hidden.mockRestore();
    }
  });

  it("another_notebook_can_be_chosen", async () => {
    const server = filled();
    server.books.push({
      id: folderId(9),
      name: "House",
      own: false,
      shared: true,
      can_edit: true,
    });
    server.files.set(fileId(30), {
      name: "Roof.md",
      parent: folderId(9),
      text: "",
      version: 1,
    });
    const { ui, names } = open(server);
    fireEvent.click(
      await ui.findByRole("menuitem", { name: "House", hidden: true }),
    );
    await waitFor(() => {
      expect(names()).toEqual(["Roof"]);
    });
    expect(ui.getByText("Shared with you")).toBeTruthy();
  });
});

describe("Open a note by its name", () => {
  async function find(words: string) {
    const app = open();
    await app.ui.findByRole("tree");
    key(app.el, "o", { ctrlKey: true });
    const dialog = within(await app.ui.findByRole("dialog"));
    const input = dialog.getByRole("combobox");
    fireEvent.input(input, { target: { value: words } });
    const found = (): string[] =>
      dialog
        .queryAllByRole("option")
        .map((o) => o.textContent.replace(/\s+/g, " ").trim());
    return { ...app, dialog, input, found };
  }

  it("open_note_finds_by_name_and_folder", async () => {
    const { input, found, dialog, el } = await find("pack");
    await waitFor(() => {
      expect(found()).toEqual(["Packing list Trips", "Backpack repair"]);
    });
    expect(await axeViolations(el)).toEqual([]);
    fireEvent.input(input, { target: { value: "trips LIST" } });
    await waitFor(() => {
      expect(found()).toEqual(["Packing list Trips"]);
    });
    fireEvent.input(input, { target: { value: "zebra" } });
    expect(
      await dialog.findByText("No note with “zebra” in its name or text."),
    ).toBeTruthy();
    expect(found()).toEqual([]);
  });

  it("open_note_works_with_the_keyboard", async () => {
    const { input, ui, found } = await find("pack");
    await waitFor(() => {
      expect(found()).toHaveLength(2);
    });
    key(input, "ArrowDown");
    await waitFor(() => {
      expect(ui.getAllByRole("option")[1]?.getAttribute("aria-selected")).toBe(
        "true",
      );
    });
    key(input, "Enter");
    expect(await ui.findByText("New strap")).toBeTruthy();
    expect(ui.queryByRole("dialog")).toBeNull();
  });
});

describe("Editing a note", () => {
  async function edit(server = filled()) {
    const app = open(server, notePath(GARDEN));
    const area = await app.ui.findByRole("textbox", {
      name: "Text of Garden",
    });
    const type = (value: string): void => {
      write(area, value);
    };
    return { ...app, area, type, garden: () => server.files.get(GARDEN) };
  }

  it("leaving_a_note_saves_it", async () => {
    const { type, ui, garden } = await edit();
    type("Beans in June");
    fireEvent.click(ui.getByRole("treeitem", { name: "Backpack repair" }));
    expect(await ui.findByText("New strap")).toBeTruthy();
    await waitFor(() => {
      expect(garden()).toMatchObject({ text: "Beans in June", version: 2 });
    });
  });

  it("a_save_by_hand_says_so", async () => {
    const { type, ui, area, garden } = await edit();
    type("Beans in June");
    expect(await ui.findByText("Saving…")).toBeTruthy();
    saveNow(area);
    expect(await ui.findByText("Saved")).toBeTruthy();
    expect(textOf(area)).toBe("Beans in June");
    expect(garden()?.version).toBe(2);
  });

  it("closing_the_window_saves", async () => {
    const { type, close, garden } = await edit();
    type("Beans in June");
    expect(await close()).toBe(true);
    expect(garden()?.text).toBe("Beans in June");
  });

  it("a_slow_save_closes_the_window_when_it_is_done", async () => {
    const server = filled();
    const real = server.api;
    let goOn = (): void => undefined;
    const held = new Promise<void>((done) => (goOn = done));
    server.api = {
      ...real,
      fetch: async (path, init) => {
        if (init?.method === "PUT") await held;
        return real.fetch(path, init);
      },
    };
    const { type, close, calls, garden } = await edit(server);
    type("Beans in June");
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    // Hub closes the page itself when nobody answered within five seconds.
    const answer = close();
    await vi.advanceTimersByTimeAsync(4000);
    vi.useRealTimers();
    expect(await answer).toBe(false);
    expect(calls.window).not.toContainEqual(["close"]);
    goOn();
    await waitFor(() => {
      expect(calls.window).toContainEqual(["close"]);
    });
    expect(garden()?.text).toBe("Beans in June");
  });

  it("reloading_with_unsaved_text_asks_first", async () => {
    const { type } = await edit();
    const asks = (): boolean =>
      !window.dispatchEvent(new Event("beforeunload", { cancelable: true }));
    expect(asks()).toBe(false);
    type("Beans in June");
    expect(asks()).toBe(true);
  });

  it("an_unchanged_note_is_not_saved", async () => {
    const { area, garden, close } = await edit();
    saveNow(area);
    expect(await close()).toBe(true);
    expect(garden()?.version).toBe(1);
  });

  it("line_ends_of_the_file_are_kept", async () => {
    const server = filled();
    server.files.set(GARDEN, {
      name: "Garden.md",
      parent: BOOK,
      text: "One\r\nTwo",
      version: 1,
    });
    const { type, close, garden } = await edit(server);
    type("One\nTwo\nThree");
    await close();
    expect(garden()?.text).toBe("One\r\nTwo\r\nThree");
  });

  it("someone_elses_change_is_kept", async () => {
    const server = filled();
    const { type, ui, area, calls, garden } = await edit(server);
    server.files.set(GARDEN, {
      name: "Garden.md",
      parent: BOOK,
      text: "Theirs",
      version: 2,
    });
    type("Mine");
    saveNow(area);
    expect(await ui.findByRole("heading", { name: "Garden (1)" })).toBeTruthy();
    expect(await ui.findByText("Mine")).toBeTruthy();
    expect(garden()?.text).toBe("Theirs");
    expect(calls.toast.at(-1)?.message).toContain("yours is in Garden (1)");
  });

  function theirs(server: NotesServer): void {
    server.files.set(GARDEN, {
      name: "Garden.md",
      parent: BOOK,
      text: "Theirs",
      version: 2,
    });
  }
  const copies = (server: NotesServer): string[] =>
    [...server.files.values()]
      .filter((file) => file.name.startsWith("Garden ("))
      .map((file) => file.text);

  it("text_typed_during_a_save_goes_on_in_the_separate_note", async () => {
    const server = filled();
    const { type, ui, area, garden } = await edit(server);
    theirs(server);
    type("Mine");
    key(area, "s", { ctrlKey: true });
    type("Mine, and more");
    expect(await ui.findByRole("heading", { name: "Garden (1)" })).toBeTruthy();
    expect(area.isConnected).toBe(true);
    expect(textOf(area)).toBe("Mine, and more");
    type("Mine, and more, and more");
    saveNow(area);
    await waitFor(() => {
      expect(copies(server)).toEqual(["Mine, and more, and more"]);
    });
    expect(garden()?.text).toBe("Theirs");
    fireEvent.click(ui.getByRole("treeitem", { name: "Garden" }));
    expect(await ui.findByText("Theirs")).toBeTruthy();
  });

  it("leaving_during_a_save_keeps_the_last_words_in_one_separate_note", async () => {
    const server = filled();
    const { type, ui, area, garden } = await edit(server);
    theirs(server);
    type("Mine");
    key(area, "s", { ctrlKey: true });
    type("Mine, and more");
    fireEvent.click(ui.getByRole("treeitem", { name: "Backpack repair" }));
    expect(await ui.findByText("New strap")).toBeTruthy();
    await waitFor(() => {
      expect(copies(server)).toEqual(["Mine, and more"]);
    });
    expect(garden()?.text).toBe("Theirs");
  });

  it("text_without_a_place_beside_the_note_goes_home", async () => {
    const server = filled();
    const { type, ui, area, garden } = await edit(server);
    server.files.set(GARDEN, {
      name: "Garden.md",
      parent: BOOK,
      text: "Theirs",
      version: 2,
    });
    server.fail = (method, path) =>
      method === "POST" && path === "/api/files/v1/files"
        ? problem(403, "urn:stube:problem:forbidden")
        : undefined;
    type("Mine");
    saveNow(area);
    const home = await ui.findByRole("button", {
      name: "Save a copy in my Home",
    });
    expect(textOf(area)).toBe("Mine");
    server.fail = undefined;
    fireEvent.click(home);
    expect(await ui.findByText("Theirs")).toBeTruthy();
    const folder = [...server.folders].find(
      ([, one]) => one.parent === HOME,
    )?.[0];
    expect(
      [...server.files.values()].filter((file) => file.parent === folder),
    ).toMatchObject([{ name: "Garden.md", text: "Mine" }]);
    expect(garden()?.text).toBe("Theirs");
  });

  it("a_failed_save_keeps_the_text", async () => {
    const server = filled();
    const { type, ui, close, garden } = await edit(server);
    server.fail = (method) =>
      method === "PUT" ? problem(500, "urn:stube:problem:internal") : undefined;
    type("Beans in June");
    fireEvent.click(ui.getByRole("treeitem", { name: "Backpack repair" }));
    await ui.findByText("New strap");
    expect(await close()).toBe(false);
    fireEvent.click(ui.getByRole("treeitem", { name: "Garden" }));
    expect(await ui.findByText("Beans in June")).toBeTruthy();
    server.fail = undefined;
    // It is tried again without being asked, and at once when the connection is back.
    window.dispatchEvent(new Event("online"));
    await waitFor(() => {
      expect(garden()?.text).toBe("Beans in June");
    });
    expect(await close()).toBe(true);
  });

  it("a_viewer_gets_no_edit", async () => {
    const server = filled();
    server.books[0] = {
      id: BOOK,
      name: "Notes",
      own: true,
      shared: true,
      can_edit: false,
    };
    const { ui, el } = open(server, notePath(GARDEN));
    await ui.findByText("Beans in May");
    key(el, "e", { ctrlKey: true });
    expect(ui.queryByRole("textbox")).toBeNull();
  });
});
