import type { ApiAccess } from "@stube/sdk";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, describe, expect, it, vi } from "vitest";
import { mount } from "./mount.ts";
import { axeViolations } from "./axe.ts";
import { uploads } from "../src/upload.ts";
import { pathId } from "../src/api.ts";
import {
  HOME,
  SPACES,
  filesContext,
  fileId,
  folder,
  folderId,
  node,
  problem,
} from "./fixtures.ts";
import { type FakeServer, fakeServer, fileOf } from "./upload-server.ts";
import { textOf, write } from "./writing.ts";

const DOCS = node(folderId(3), "Docs");
const DISK = node(folderId(4), "Disk", { origin: "external" });

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  await uploads.idle();
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

/** A window on `shown`, whose upload and create requests reach `server`. */
function open(
  shown = DOCS,
  server: FakeServer = fakeServer(),
  content?: Response,
) {
  const el = document.createElement("div");
  document.body.append(el);
  const base = filesContext({
    route: `/folder/${shown.id}`,
    api: {
      ...SPACES,
      "GET /api/v1/ui/manifest": { modules: [] },
      ...folder(
        shown,
        content
          ? [node(fileId(8), "Route.MD"), node(fileId(9), "Other.md")]
          : [],
        [node(HOME, "")],
      ),
      [`GET /api/files/v1/files/${pathId(fileId(8))}/content`]: () => content,
    },
  });
  let checks = 0;
  const api: ApiAccess = {
    mediaUrl: (path) => `https://stube.test${path}`,
    fetch: (path, init) => {
      if (path.includes("/changes?")) checks += 1;
      return path.startsWith("/api/v1/uploads") ||
        (init?.method === "POST" && path.startsWith("/api/files/v1/f"))
        ? server.api.fetch(path, init)
        : base.api.fetch(path, init);
    },
  };
  const handle = mount(el, { ...base, api });
  const loaded = (): Promise<void> =>
    waitFor(() => {
      expect(base.calls.window).toContainEqual(["setTitle", shown.name]);
    });
  let mounted = true;
  const close = async (): Promise<void> => {
    if (!mounted) return;
    mounted = false;
    await handle.unmount();
  };
  cleanup.push(close);
  return { el, ctx: base, server, close, loaded, checks: () => checks };
}

/** Drops `files` from the operating system onto the loaded folder's contents. */
async function drop(
  { el, loaded }: { el: HTMLElement; loaded: () => Promise<void> },
  files: readonly File[],
): Promise<void> {
  await loaded();
  const target = el.querySelector<HTMLElement>(".content");
  if (!target) throw new Error("no drop target");
  fireEvent.drop(target, {
    dataTransfer: { items: [], files, types: ["Files"] },
  });
}

const button = (el: HTMLElement, label: string): HTMLElement => {
  const found = [...el.querySelectorAll<HTMLElement>("button")].find(
    (candidate) =>
      (candidate.getAttribute("aria-label") ?? candidate.textContent.trim()) ===
      label,
  );
  if (!found) throw new Error(`no ${label} button`);
  return found;
};

describe("Files uploads", () => {
  it("a refused name is listed with its reason and no Retry", async () => {
    const server = fakeServer();
    server.onRequest = (method, path) =>
      method === "POST" && path === "/api/files/v1/files"
        ? problem(400, "urn:stube:problem:validation", "Validation failed", {
            errors: [
              {
                pointer: "/name",
                detail: "must not start or end with whitespace",
              },
            ],
          })
        : undefined;
    const window = open(DOCS, server);
    await drop(window, [fileOf("notes.txt ", 3)]);
    await waitFor(() => {
      expect(window.el.textContent).toContain(
        "The name “notes.txt ” must not start or end with whitespace.",
      );
    });
    expect(
      window.el.querySelector('[aria-label="Retry notes.txt "]'),
    ).toBeNull();
    button(window.el, "Clear list").click();
  });

  it.each([false, true])(
    "shows_saved_copy_after_offline_edit (closed: %s)",
    async (closed) => {
      const window = open();
      const other = open(node(folderId(31), "Other"), window.server);
      await Promise.all([window.loaded(), other.loaded()]);
      await waitFor(() => {
        expect(window.checks()).toBe(1);
      });
      window.server.onRequest = (method, path) => {
        if (method !== "POST" || path !== "/api/files/v1/files")
          return undefined;
        if (closed) window.ctx.window.close();
        return Response.json({ name: "directions (2).md" }, { status: 201 });
      };
      await drop(window, [fileOf("directions.md", 24)]);
      await waitFor(() => {
        if (!closed) expect(window.checks()).toBeGreaterThan(1);
        expect((closed ? window : other).ctx.calls.toast).toEqual([]);
        expect((closed ? other : window).ctx.calls.toast).toContainEqual({
          message: "Saved a separate copy as directions (2).md.",
          opts: { kind: "success" },
        });
      });
    },
  );

  it("queue_survives_window_close", async () => {
    const window = open();
    const { ctx, server, close } = window;
    await drop(window, [fileOf("a.bin", 10), fileOf("b.bin", 5)]);
    await close();

    await waitFor(() => {
      expect(server.files.map((f) => [f.name, f.parent])).toEqual([
        ["a.bin", DOCS.id],
        ["b.bin", DOCS.id],
      ]);
    });
    await uploads.idle();
    // The tray showed the batch and ended it.
    expect(ctx.calls.progress.map((p) => p.taskId)).toContain("files-upload");
    expect(ctx.calls.progress.at(-1)?.state).toBeNull();
  });

  it("looks_for_changes_at_once_after_upload_commits", async () => {
    const window = open();
    await waitFor(() => {
      expect(window.checks()).toBe(1);
    });
    await drop(window, [fileOf("fresh.bin", 3)]);
    await waitFor(() => {
      expect(window.server.files.map((file) => file.name)).toEqual([
        "fresh.bin",
      ]);
      expect(window.checks()).toBeGreaterThan(1);
    });
  });

  it("pasted_files_upload_into_the_folder", async () => {
    const window = open();
    await window.loaded();
    const root = window.el.querySelector<HTMLElement>(".files");
    if (!root) throw new Error("no window root");
    fireEvent.paste(root, {
      clipboardData: { items: [], files: [fileOf("shot.png", 3)] },
    });
    await waitFor(() => {
      expect(window.server.files.map((f) => [f.name, f.parent])).toEqual([
        ["shot.png", DOCS.id],
      ]);
    });
  });

  it("file_dropped_on_the_sidebar_goes_to_the_shown_folder", async () => {
    const window = open();
    const { ctx, server } = window;
    await window.loaded();
    const sidebar = window.el.querySelector<HTMLElement>(".sidebar");
    if (!sidebar) throw new Error("no sidebar");
    const event = fireEvent.drop(sidebar, {
      dataTransfer: {
        items: [],
        files: [fileOf("a.bin", 1)],
        types: ["Files"],
      },
    });
    // Taken, so the browser does not open the file in place of the app.
    expect(event).toBe(false);
    await waitFor(() => {
      expect(server.files.map((f) => f.name)).toEqual(["a.bin"]);
    });
    expect(ctx.calls.toast).toEqual([]);
  });

  it("drop_onto_external_folder_is_refused", async () => {
    const window = open(DISK);
    const { ctx, server } = window;
    await drop(window, [fileOf("a.bin", 4)]);
    expect(ctx.calls.toast.at(-1)?.message).toMatch(/external disk/);
    expect(server.log).toEqual([]);
    expect(uploads.items).toEqual([]);
  });

  it("panel_resumes_after_full_quota", async () => {
    const server = fakeServer();
    server.onCreate = () =>
      problem(
        507,
        "urn:stube:problem:insufficient-storage",
        "Insufficient storage",
      );
    const window = open(DOCS, server);
    const { el } = window;
    await drop(window, [fileOf("a.bin", 4)]);

    const panel = await waitFor(() => {
      const found = el.querySelector<HTMLElement>("[aria-label=Uploads]");
      if (!found) throw new Error("no upload panel");
      expect(found.textContent).toContain(
        "There is no space left for this upload. Ask a household admin.",
      );
      return found;
    });
    server.onCreate = null;
    fireEvent.click(button(panel, "Resume uploads"));
    await waitFor(() => {
      expect(server.files.map((f) => f.name)).toEqual(["a.bin"]);
    });
  });
});

describe("Offline notes", () => {
  async function edit() {
    const win = open();
    await win.loaded();
    const ui = within(win.el);
    fireEvent.click(button(win.el, "Upload"));
    fireEvent.click(await ui.findByText("Edit offline note"));
    const note = new File(["# Bridge"], "directions.md");
    fireEvent.change(await ui.findByLabelText("Markdown file"), {
      target: { files: [note] },
    });
    const editor = await ui.findByRole("textbox", { name: /^Text of/ });
    write(editor, "# Café");
    return { ...win, ui, editor };
  }

  it("edits_local_directions", async () => {
    vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:map");
    const { ui, server } = await edit();
    const map = new File(["map"], "map.png", { type: "image/png" });
    fireEvent.change(ui.getByLabelText("Map or photo"), {
      target: { files: [map] },
    });
    expect(await ui.findByAltText("map.png")).toBeTruthy();
    expect(server.log).toEqual([]);
    expect(await axeViolations(ui.getByRole("dialog"))).toEqual([]);
    fireEvent.click(ui.getByText("Upload copy"));
    await uploads.idle();
    expect(server.files).toMatchObject([
      {
        name: "directions.md",
        parent: DOCS.id,
        on_conflict: "rename",
        media_type: "text/markdown",
      },
    ]);
    expect(new TextDecoder().decode(server.uploads.get("u1")?.bytes[0])).toBe(
      "# Café",
    );
  });

  it("never_uploads_maps_dropped_or_pasted_into_the_editor", async () => {
    const { ui, server } = await edit();
    const dialog = ui.getByRole("dialog");
    const data = { items: [], files: [fileOf("map.png", 4)], types: ["Files"] };
    fireEvent.drop(dialog, { dataTransfer: data });
    fireEvent.paste(dialog, { clipboardData: data });
    await new Promise((resolve) => setTimeout(resolve, 0));
    await uploads.idle();
    expect(server.log).toEqual([]);
  });

  it("allows_the_same_draft_after_cancelling", async () => {
    const { ui, el } = await edit();
    uploads.pause();
    try {
      fireEvent.click(ui.getByText("Upload copy"));
      fireEvent.click(await ui.findByLabelText("Cancel directions.md"));
      fireEvent.click(button(el, "Upload"));
      fireEvent.click(await ui.findByText("Resume note"));
      const send = await ui.findByRole("button", { name: "Upload copy" });
      expect(send.hasAttribute("disabled")).toBe(false);
    } finally {
      uploads.resume();
    }
  });

  it("keeps_denied_draft", async () => {
    const { ui, server, el } = await edit();
    server.onRequest = (_, path) =>
      path === "/api/files/v1/files"
        ? problem(404, "urn:stube:problem:not-found", "Not found")
        : undefined;
    fireEvent.click(ui.getByText("Upload copy"));
    await uploads.idle();
    expect(server.files).toEqual([]);
    expect(await ui.findByText("Not found")).toBeTruthy();
    fireEvent.click(button(el, "Upload"));
    fireEvent.click(await ui.findByText("Resume note"));
    expect(textOf(await ui.findByRole("textbox", { name: /^Text of/ }))).toBe(
      "# Café",
    );
  });
});

describe("Managed notes", () => {
  async function edit(content: Response) {
    const win = open(DOCS, fakeServer(), content);
    const ui = within(win.el);
    fireEvent.click(await ui.findByText("Route.MD"));
    fireEvent.click(await ui.findByRole("button", { name: "Edit note" }));
    return { ...win, ui };
  }

  it("keeps_external_notes_read_only", async () => {
    const { el } = open(DISK, fakeServer(), new Response("# Remote"));
    const ui = within(el);
    fireEvent.click(await ui.findByText("Route.MD"));
    await waitFor(() => {
      expect(el.querySelector('[aria-selected="true"]')?.textContent).toContain(
        "Route.MD",
      );
    });
    expect(ui.queryByRole("button", { name: "Edit note" })).toBeNull();
  });

  it("opens_managed_note", async () => {
    const { ui, server } = await edit(new Response("# Start"));
    const editor = await ui.findByRole("textbox", { name: /^Text of/ });
    write(editor, "# New route");
    fireEvent.click(ui.getByText("Close"));
    fireEvent.click(await ui.findByText("Other.md"));
    expect(ui.queryByRole("button", { name: "Edit note" })).toBeNull();
    fireEvent.click(await ui.findByRole("button", { name: "Resume note" }));
    expect(textOf(await ui.findByRole("textbox", { name: /^Text of/ }))).toBe(
      "# New route",
    );
    fireEvent.click(ui.getByText("Upload copy"));
    await uploads.idle();
    expect(server.files).toMatchObject([
      { name: "Route.MD", parent: DOCS.id, on_conflict: "rename" },
    ]);
    expect(new TextDecoder().decode(server.uploads.get("u1")?.bytes[0])).toBe(
      "# New route",
    );
  });

  it.each([
    [
      () => problem(404, "urn:stube:problem:not-found", "Note unavailable"),
      "Note unavailable",
    ],
    [
      () => new Response(new Uint8Array([255])),
      "Could not read the file as UTF-8 Markdown.",
    ],
    [
      () => new Response(new Uint8Array(1024 * 1024 + 1)),
      "This note exceeds 1 MiB.",
    ],
  ] as const)("opens_managed_note refuses %s", async (response, message) => {
    const { ui, server } = await edit(response());
    expect(await ui.findByText(message)).toBeTruthy();
    expect(ui.queryByRole("textbox", { name: /^Text of/ })).toBeNull();
    expect(server.log).toEqual([]);
  });
});

describe("New notes", () => {
  async function start(name: string) {
    const win = open();
    await win.loaded();
    const ui = within(win.el);
    fireEvent.click(button(win.el, "New note"));
    const field = await ui.findByLabelText("Name");
    fireEvent.input(field, { target: { value: name } });
    fireEvent.submit(field);
    return { ...win, ui };
  }

  it("creates_a_new_note", async () => {
    const { ui, el, server } = await start("Shopping");
    const editor = await ui.findByRole("textbox", { name: /^Text of/ });
    expect(textOf(editor)).toBe("");
    const create = ui.getByRole("button", { name: "Create note" });
    expect(create.hasAttribute("disabled")).toBe(true);
    write(editor, "Milk");
    expect(server.log).toEqual([]);
    expect(await axeViolations(ui.getByRole("dialog"))).toEqual([]);
    fireEvent.click(create);
    await uploads.idle();
    expect(server.files).toMatchObject([
      {
        name: "Shopping.md",
        parent: DOCS.id,
        on_conflict: "rename",
        media_type: "text/markdown",
      },
    ]);
    expect(new TextDecoder().decode(server.uploads.get("u1")?.bytes[0])).toBe(
      "Milk",
    );
    // A created note leaves no draft behind, so the next one can start.
    fireEvent.click(button(el, "New note"));
    expect(await ui.findByLabelText("Name")).toBeTruthy();
    expect(ui.queryByRole("button", { name: "Resume note" })).toBeNull();
  });

  it.each(["a/b", "a\\b"])("refuses_the_note_name_%s", async (name) => {
    const { ui } = await start(name);
    expect(await ui.findByText("A name can't contain / or \\.")).toBeTruthy();
    expect(ui.queryByRole("textbox", { name: /^Text of/ })).toBeNull();
  });

  it("keeps_a_markdown_extension", async () => {
    const { ui } = await start("plan.markdown");
    expect(
      await ui.findByRole("heading", { name: "plan.markdown" }),
    ).toBeTruthy();
  });

  it("drops_an_untouched_blank_note", async () => {
    const { ui, el } = await start("Shopping");
    await ui.findByRole("textbox", { name: /^Text of/ });
    fireEvent.click(ui.getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(ui.queryByRole("textbox", { name: /^Text of/ })).toBeNull();
    });
    fireEvent.click(button(el, "Upload"));
    expect(await ui.findByText("Edit offline note")).toBeTruthy();
  });

  it("keeps_a_denied_new_note", async () => {
    const { ui, el, server } = await start("Shopping");
    server.onRequest = (_, path) =>
      path === "/api/files/v1/files"
        ? problem(404, "urn:stube:problem:not-found", "Not found")
        : undefined;
    const editor = await ui.findByRole("textbox", { name: /^Text of/ });
    write(editor, "Milk");
    fireEvent.click(ui.getByRole("button", { name: "Create note" }));
    await uploads.idle();
    expect(server.files).toEqual([]);
    expect(await ui.findByText("Not found")).toBeTruthy();
    // New note opens the draft that is still here, and never replaces it.
    fireEvent.click(button(el, "New note"));
    expect(textOf(await ui.findByRole("textbox", { name: /^Text of/ }))).toBe(
      "Milk",
    );
  });

  /** A note whose upload is held while the person reopens its draft. */
  async function reopenedWhileQueued() {
    const win = await start("Shopping");
    const editor = await win.ui.findByRole("textbox", { name: /^Text of/ });
    write(editor, "Milk");
    uploads.pause();
    fireEvent.click(win.ui.getByRole("button", { name: "Create note" }));
    fireEvent.click(button(win.el, "New note"));
    return {
      ...win,
      editor: await win.ui.findByRole("textbox", { name: /^Text of/ }),
    };
  }

  it("says_a_reopened_note_was_created_and_does_not_create_it_twice", async () => {
    const { ui, el, server } = await reopenedWhileQueued();
    uploads.resume();
    await uploads.idle();
    expect(
      await ui.findByText("Shopping.md was created in Docs."),
    ).toBeTruthy();
    const create = ui.getByRole("button", { name: "Create note" });
    expect(create.hasAttribute("disabled")).toBe(true);
    expect(server.files).toHaveLength(1);
    // Closing it leaves nothing to keep.
    fireEvent.click(ui.getByRole("button", { name: "Close" }));
    fireEvent.click(button(el, "New note"));
    expect(await ui.findByLabelText("Name")).toBeTruthy();
  });

  it("keeps_edits_made_while_a_note_was_being_created", async () => {
    const { ui, editor, server } = await reopenedWhileQueued();
    write(editor, "Milk and eggs");
    uploads.resume();
    await uploads.idle();
    expect(
      await ui.findByText(
        /The first version of Shopping\.md is already in Docs\./,
      ),
    ).toBeTruthy();
    expect(textOf(editor)).toBe("Milk and eggs");
    expect(
      ui.getByRole("button", { name: "Create note" }).hasAttribute("disabled"),
    ).toBe(false);
    expect(server.files).toHaveLength(1);
  });

  it("offers_no_new_note_on_an_external_disk", async () => {
    const win = open(DISK);
    await win.loaded();
    expect(win.el.textContent).toContain("This folder is empty");
    expect(() => button(win.el, "New note")).toThrow("no New note button");
  });
});
