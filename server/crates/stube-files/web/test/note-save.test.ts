import type { ApiAccess } from "@stube/sdk";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { mount } from "./mount.ts";
import { pathId } from "../src/api.ts";
import { uploads } from "../src/upload.ts";
import { axeViolations } from "./axe.ts";
import {
  HOME,
  SPACES,
  fileId,
  filesContext,
  folder,
  folderId,
  node,
  problem,
} from "./fixtures.ts";
import { DOCS, NOTE, notes } from "./note-server.ts";
import { textOf, write } from "./writing.ts";

const cleanup: (() => unknown)[] = [];
// The first page and the first look of axe cost a multiple of the next ones, so they come before the tests.
beforeAll(async () => {
  const { el, type, save } = await edit();
  type("# Before");
  fireEvent.click(save());
  await axeViolations(el);
  await clear();
}, 60_000);
afterEach(clear);
async function clear(): Promise<void> {
  for (const off of cleanup.splice(0)) await off();
  await uploads.idle();
  document.body.replaceChildren();
}

function open(server = notes()) {
  const el = document.createElement("div");
  document.body.append(el);
  const base = filesContext({
    route: `/folder/${DOCS.id}`,
    api: {
      ...SPACES,
      "GET /api/v1/ui/manifest": { modules: [] },
      ...folder(
        DOCS,
        [node(NOTE, "Route.MD"), node(fileId(9), "Other.md")],
        [node(HOME, "")],
      ),
    },
  });
  const api: ApiAccess = {
    mediaUrl: (path) => `https://stube.test${path}`,
    fetch: async (path, init = {}) =>
      (await server.route(path, init)) ??
      (path.startsWith("/api/v1/uploads")
        ? server.upload(path, init)
        : base.api.fetch(path, init)),
  };
  const handle = mount(el, { ...base, api });
  cleanup.push(() => handle.unmount());
  return { el, ctx: base, server, ui: within(el) };
}

async function edit(server = notes()) {
  const win = open(server);
  fireEvent.click(await win.ui.findByText("Route.MD"));
  fireEvent.click(await win.ui.findByRole("button", { name: "Edit note" }));
  const editor = await win.ui.findByRole("textbox", { name: /^Text of/ });
  const type = (value: string): void => {
    write(editor, value);
  };
  const save = (): HTMLElement =>
    win.ui.getByRole("button", { name: "Save note" });
  return { ...win, editor, type, save };
}

const note = (server: ReturnType<typeof notes>) =>
  server.files.get(pathId(NOTE));
const texts = (server: ReturnType<typeof notes>) =>
  [...server.files.values()].map(({ name, text }) => [name, text]);

describe("Saving a note in place", () => {
  it("saves_the_same_note_twice", async () => {
    const { ui, server, type, save } = await edit();
    expect(save().hasAttribute("disabled")).toBe(true);
    type("# One");
    expect(ui.getByText(/Save note updates Route\.MD\./)).toBeTruthy();
    expect(await axeViolations(ui.getByRole("dialog"))).toEqual([]);
    fireEvent.click(save());
    expect(await ui.findByText("Saved Route.MD.")).toBeTruthy();
    expect(save().hasAttribute("disabled")).toBe(true);
    type("# Two");
    fireEvent.click(save());
    await waitFor(() => {
      expect(note(server)?.version).toBe(3);
    });
    expect(texts(server)).toEqual([["Route.MD", "# Two"]]);
    expect(server.puts.map((put) => put.ifMatch)).toEqual(['"1"', '"2"']);
    expect(server.creates).toEqual([]);
    // Saved and unchanged leaves no draft behind.
    await ui.findByText("Saved Route.MD.");
    fireEvent.click(ui.getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(ui.queryByRole("textbox", { name: /^Text of/ })).toBeNull();
    });
    expect(ui.queryByRole("button", { name: "Resume note" })).toBeNull();
  });

  it("keeps_both_after_a_concurrent_edit", async () => {
    const { ui, server, type, save } = await edit();
    Object.assign(note(server) ?? {}, { text: "# Theirs", version: 2 });
    type("# Mine");
    fireEvent.click(save());
    expect(
      await ui.findByText(
        "Someone else changed Route.MD since you opened it, so nothing was overwritten. Your text is saved as Route (1).MD. Save note now updates Route (1).MD.",
      ),
    ).toBeTruthy();
    expect(texts(server)).toEqual([
      ["Route.MD", "# Theirs"],
      ["Route (1).MD", "# Mine"],
    ]);
    type("# Mine, later");
    fireEvent.click(save());
    expect(await ui.findByText("Saved Route (1).MD.")).toBeTruthy();
    expect(texts(server)).toEqual([
      ["Route.MD", "# Theirs"],
      ["Route (1).MD", "# Mine, later"],
    ]);
    // Everything is in the folder, so closing leaves no draft behind.
    fireEvent.click(ui.getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(ui.queryByRole("textbox", { name: /^Text of/ })).toBeNull();
    });
    expect(ui.queryByRole("button", { name: "Resume note" })).toBeNull();
  });

  it("retries_a_lost_reply", async () => {
    const { ui, server, type, save } = await edit();
    server.state.fail = () => "lost";
    type("# Once");
    fireEvent.click(save());
    expect(await ui.findByText(/Stube didn't confirm the save/)).toBeTruthy();
    server.state.fail = undefined;
    fireEvent.click(save());
    expect(await ui.findByText("Saved Route.MD.")).toBeTruthy();
    expect(note(server)?.version).toBe(2);
    expect(server.creates).toEqual([]);
  });

  it("takes_the_same_text_as_already_saved", async () => {
    const { ui, server, type, save } = await edit();
    Object.assign(note(server) ?? {}, { text: "# Same", version: 2 });
    type("# Same");
    fireEvent.click(save());
    expect(await ui.findByText("Saved Route.MD.")).toBeTruthy();
    expect(server.creates).toEqual([]);
  });

  it("says_that_a_note_moved", async () => {
    const { ui, server, type, save } = await edit();
    Object.assign(note(server) ?? {}, { parent: folderId(5), name: "Way.md" });
    type("# There");
    fireEvent.click(save());
    expect(
      await ui.findByText(
        "Saved Way.md. It was renamed or moved since you opened it.",
      ),
    ).toBeTruthy();
  });

  it.each([
    [404, "not-found", "You can no longer open this note."],
    [403, "forbidden", "You can view this note but not change it."],
    [507, "insufficient-storage", "There isn't enough storage space."],
  ] as const)(
    "keeps_the_draft_when_refused with %i",
    async (status, type_, message) => {
      const { ui, server, type, save } = await edit();
      server.state.fail = () =>
        problem(status, `urn:stube:problem:${type_}`, "Refused");
      type("# Kept");
      fireEvent.click(save());
      expect(
        await ui.findByText(
          `${message} Nothing was saved. Your text is still here.`,
        ),
      ).toBeTruthy();
      expect(texts(server)).toEqual([["Route.MD", "# Start"]]);
      fireEvent.click(ui.getByRole("button", { name: "Close" }));
      fireEvent.click(await ui.findByRole("button", { name: "Resume note" }));
      expect(textOf(await ui.findByRole("textbox", { name: /^Text of/ }))).toBe(
        "# Kept",
      );
    },
  );

  it.each([
    [
      "account",
      "Your storage is full. Delete files for good or ask a household admin for more space.",
    ],
    [
      "household",
      "This household's storage is full. Ask a household admin for more space.",
    ],
    [
      "instance",
      "The server is out of space. Ask whoever runs it to make room.",
    ],
  ])("says_which_storage_is_full for %s", async (scope, message) => {
    const { ui, server, type, save } = await edit();
    server.state.fail = () =>
      problem(507, "urn:stube:problem:insufficient-storage", "Full", { scope });
    type("# Kept");
    fireEvent.click(save());
    expect(
      await ui.findByText(
        `${message} Nothing was saved. Your text is still here.`,
      ),
    ).toBeTruthy();
    expect(textOf(ui.getByRole("textbox", { name: /^Text of/ }))).toBe(
      "# Kept",
    );
  });

  it("saves_a_copy_on_purpose", async () => {
    const { ui, server, type } = await edit();
    type("# Beside");
    fireEvent.click(ui.getByRole("button", { name: "Save a copy" }));
    await waitFor(() => {
      expect(server.creates).toEqual(["Route.MD"]);
    });
    await uploads.idle();
    expect(texts(server)).toEqual([
      ["Route.MD", "# Start"],
      ["Route (1).MD", "# Beside"],
    ]);
    expect(server.puts).toEqual([]);
  });

  it("tells_about_a_conflict_after_the_editor_is_closed", async () => {
    const server = notes();
    let release = (): void => undefined;
    server.state.hold = new Promise<void>((resolve) => {
      release = resolve;
    });
    const { ui, ctx, type, save } = await edit(server);
    Object.assign(note(server) ?? {}, { text: "# Theirs", version: 2 });
    type("# Mine");
    fireEvent.click(save());
    fireEvent.click(ui.getByRole("button", { name: "Close" }));
    release();
    await waitFor(() => {
      expect(ctx.calls.toast.at(-1)?.message).toContain(
        "Your text is saved as Route (1).MD.",
      );
    });
  });

  it("continues_from_a_new_note", async () => {
    const { ui, el, server } = open();
    await ui.findByText("Route.MD");
    fireEvent.click(within(el).getByRole("button", { name: "New note" }));
    const field = await ui.findByLabelText("Name");
    fireEvent.input(field, { target: { value: "Shopping" } });
    fireEvent.submit(field);
    const editor = await ui.findByRole("textbox", { name: /^Text of/ });
    write(editor, "Milk");
    uploads.pause();
    fireEvent.click(ui.getByRole("button", { name: "Create note" }));
    fireEvent.click(within(el).getByRole("button", { name: "New note" }));
    const again = await ui.findByRole("textbox", { name: /^Text of/ });
    uploads.resume();
    expect(
      await ui.findByText(
        "Shopping.md was created in Docs. Save note now updates it.",
      ),
    ).toBeTruthy();
    write(again, "Milk and eggs");
    fireEvent.click(ui.getByRole("button", { name: "Save note" }));
    expect(await ui.findByText("Saved Shopping.md.")).toBeTruthy();
    expect(texts(server)).toEqual([
      ["Route.MD", "# Start"],
      ["Shopping.md", "Milk and eggs"],
    ]);
  });

  it("offers_only_a_copy_without_a_version", async () => {
    const server = notes();
    server.state.etags = false;
    const { ui } = await edit(server);
    expect(ui.queryByRole("button", { name: "Save note" })).toBeNull();
    expect(ui.getByRole("button", { name: "Upload copy" })).toBeTruthy();
  });
});
