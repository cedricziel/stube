import type { ApiAccess } from "@stube/sdk";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mount } from "../src/index.ts";
import { pathId } from "../src/api.ts";
import { parseNote } from "../src/note-tree.ts";
import { axeViolations } from "./axe.ts";
import { HOME, SPACES, filesContext, folderId, node, nodePath, problem } from "./fixtures.ts";
import { DOCS, NOTE, notes } from "./note-server.ts";

const NOTES = folderId(70);
const cleanup: (() => unknown)[] = [];
beforeEach(() => {
  // jsdom has no workers.
  vi.stubGlobal(
    "Worker",
    class {
      onmessage?: (event: MessageEvent) => void;
      postMessage(text: string): void {
        queueMicrotask(() =>
          this.onmessage?.(new MessageEvent("message", { data: parseNote(text) })),
        );
      }
      terminate(): void {
        return;
      }
    },
  );
});
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

/** The page of a note for a person with `may`; without `parent` its folder is hidden from them. */
function open(may: readonly string[], parent: string | null = DOCS.id, api: Record<string, unknown> = {}) {
  const server = notes();
  const el = document.createElement("div");
  document.body.append(el);
  const base = filesContext({
    route: `/file/${NOTE}`,
    api: {
      ...SPACES,
      [nodePath(NOTE)]: node(NOTE, "Route.MD", { parent }),
      "POST /api/v1/authz/check": async (request: Request) => {
        const { permission } = (await request.json()) as { permission: string };
        return Response.json({ allowed: may.includes(permission) });
      },
      "POST /api/files/v1/folders": async (request: Request) => {
        expect(await request.json()).toEqual({ parent: HOME, name: "Notes" });
        return Response.json({ id: NOTES }, { status: 201 });
      },
      ...api,
    },
  });
  const fetch: ApiAccess["fetch"] = async (path, init = {}) =>
    (await server.route(path.replace("?disposition=inline", ""), init)) ??
    (path.startsWith("/api/v1/uploads") ? server.upload(path, init) : base.api.fetch(path, init));
  const handle = mount(el, { ...base, api: { ...base.api, fetch } });
  cleanup.push(() => handle.unmount());
  const file = server.files.get(pathId(NOTE));
  if (!file) throw new Error("no note");
  return { el, ctx: base, server, file, ui: within(el) };
}

async function edit(win: ReturnType<typeof open>, text: string) {
  fireEvent.click(await win.ui.findByRole("button", { name: "Edit note" }));
  const editor = await win.ui.findByDisplayValue("# Start");
  fireEvent.input(editor, { target: { value: text } });
  return editor;
}
const press = (win: ReturnType<typeof open>, name: string): void => {
  fireEvent.click(win.ui.getByRole("button", { name }));
};
/** Until the page asked what the person may do, and drew the answer. */
const asked = async (win: ReturnType<typeof open>): Promise<void> => {
  await win.ui.findByRole("heading", { name: "Start" });
  await waitFor(() => {
    expect(win.ctx.calls.api.filter((call) => call === "POST /api/v1/authz/check")).toHaveLength(2);
  });
  await new Promise((resolve) => setTimeout(resolve, 20));
};

describe("Editing from a note's page", () => {
  it("edit_starts_from_the_note_and_shows_the_saved_text", async () => {
    const win = open(["edit"]);
    await edit(win, "# Finish");
    expect(await axeViolations(win.ui.getByRole("dialog"))).toEqual([]);
    press(win, "Save note");
    await win.ui.findByText("Saved Route.MD.");
    press(win, "Close");
    expect(await win.ui.findByRole("heading", { name: "Finish" })).toBeTruthy();
    expect(win.server.puts.map((put) => put.ifMatch)).toEqual(['"1"']);
    expect(win.server.creates).toEqual([]);
    expect(win.ui.getByRole("button", { name: "Edit note" })).toBeTruthy();
  });

  it("a_closed_draft_is_resumed", async () => {
    const win = open(["edit"]);
    await edit(win, "# Half");
    press(win, "Close");
    fireEvent.click(await win.ui.findByRole("button", { name: "Resume note" }));
    expect(await win.ui.findByDisplayValue("# Half")).toBeTruthy();
    expect(win.file.text).toBe("# Start");
  });

  it("a_viewer_gets_no_edit", async () => {
    const win = open(["view"]);
    await asked(win);
    expect(win.ui.queryByRole("button", { name: "Edit note" })).toBeNull();
  });

  it("access_that_ended_while_writing_keeps_the_text", async () => {
    const win = open(["edit"]);
    await edit(win, "# Kept");
    win.server.state.fail = () => problem(403, "urn:stube:problem:forbidden");
    press(win, "Save note");
    await win.ui.findByText(/You can view this note but not change it/);
    expect(win.file.text).toBe("# Start");
    expect(win.ui.getByDisplayValue("# Kept")).toBeTruthy();
  });

  it("a_note_shared_alone_is_saved_in_place", async () => {
    const win = open(["edit"], null);
    await edit(win, "# Together");
    press(win, "Save note");
    // Its folder is unknown before and after, which is no move.
    expect(await win.ui.findByText("Saved Route.MD.")).toBeTruthy();
    expect(win.file.text).toBe("# Together");
    expect(win.server.creates).toEqual([]);
  });

  it.each([
    ["hidden", null],
    ["view only", DOCS.id],
  ])("a_conflict_without_a_folder_keeps_the_draft (%s)", async (_, parent) => {
    const win = open(["edit"], parent);
    await edit(win, "# Mine");
    Object.assign(win.file, { text: "# Theirs", version: 2 });
    win.server.state.fail = (method) =>
      method === "POST" ? problem(403, "urn:stube:problem:forbidden") : undefined;
    press(win, "Save note");
    await win.ui.findByText(/nothing was overwritten. Your text is still here/);
    expect(win.ui.getByDisplayValue("# Mine")).toBeTruthy();
    expect(win.file.text).toBe("# Theirs");
    expect(win.server.creates).toEqual([]);

    win.server.state.fail = undefined;
    press(win, "Save a copy in Notes");
    await win.ui.findByText(/^Your text is saved as Route \(1\)\.MD in Notes in your Home\./);
    const copy = [...win.server.files.values()].at(-1);
    expect(copy).toMatchObject({ parent: NOTES, text: "# Mine" });
    press(win, "Close");
    // The page shows what the other person wrote.
    expect(await win.ui.findByRole("heading", { name: "Theirs" })).toBeTruthy();
  });

  it("a_copy_that_fails_keeps_the_draft", async () => {
    const win = open(["edit"], null, {
      "POST /api/files/v1/folders": problem(507, "urn:stube:problem:insufficient-storage"),
    });
    await edit(win, "# Mine");
    press(win, "Save a copy in Notes");
    await win.ui.findByText(/There isn't enough storage space\. Nothing was saved/);
    expect(win.ui.getByDisplayValue("# Mine")).toBeTruthy();
    expect(win.server.creates).toEqual([]);
  });
});

describe("Sharing from a note's page", () => {
  it("share_opens_the_sharing_panel_for_the_note", async () => {
    const object = encodeURIComponent(NOTE);
    const empty = { items: [], next_cursor: null };
    const win = open(["share"], DOCS.id, {
      "GET /api/v1/household/members?limit=200": empty,
      [`GET /api/v1/shares?object=${object}&limit=200`]: empty,
      [`GET /api/v1/share-links?object=${object}&limit=200`]: empty,
    });
    fireEvent.click(await win.ui.findByRole("button", { name: "Share" }));
    const dialog = await win.ui.findByRole("dialog", { name: "Share Route.MD" });
    await waitFor(() => {
      expect(dialog.querySelector("section[aria-label=Sharing] [data-ready]")).toBeTruthy();
    });
    expect(await axeViolations(dialog)).toEqual([]);
    fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(win.ui.queryByRole("dialog")).toBeNull();
    });
  });

  it("without_the_right_to_share_there_is_no_button", async () => {
    const win = open(["edit"]);
    await asked(win);
    await win.ui.findByRole("button", { name: "Edit note" });
    expect(win.ui.queryByRole("button", { name: "Share" })).toBeNull();
  });
});
