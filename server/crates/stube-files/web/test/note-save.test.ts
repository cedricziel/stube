import type { ApiAccess } from "@stube/sdk";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { afterEach, describe, expect, it } from "vitest";
import { mount } from "../src/index.ts";
import { uploads } from "../src/upload.ts";
import { pathId } from "../src/api.ts";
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
import { fakeServer } from "./upload-server.ts";

const DOCS = node(folderId(3), "Docs");
const NOTE = fileId(8);

const cleanup: (() => unknown)[] = [];
afterEach(async () => {
  for (const off of cleanup.splice(0)) await off();
  await uploads.idle();
  document.body.replaceChildren();
});

interface Stored {
  name: string;
  text: string;
  version: number;
  parent: string;
}

/** Files' content and create routes over one note, with the server's preconditions. */
function notes() {
  const uploading = fakeServer();
  const blobs = new Map<string, string>();
  const files = new Map<string, Stored>([
    [pathId(NOTE), { name: "Route.MD", text: "# Start", version: 1, parent: DOCS.id }],
  ]);
  const answered = new Map<string, () => Response>();
  const state = {
    files,
    puts: [] as { id: string; ifMatch: string; key: string }[],
    creates: [] as string[],
    /** Answers instead of the route; `"lost"` runs the route and drops its reply. */
    fail: undefined as ((method: string) => Response | "lost" | undefined) | undefined,
    /** Held until it resolves, before a PUT is applied. */
    hold: undefined as Promise<void> | undefined,
    etags: true,
  };
  const item = (id: string, file: Stored) => ({
    id: `stube:files:file:${id}`,
    kind: "file",
    name: file.name,
    parent: file.parent,
    content_version: file.version,
  });
  const tag = (file: Stored): Record<string, string> =>
    state.etags ? { etag: `"${String(file.version)}"` } : {};
  async function route(path: string, init: RequestInit): Promise<Response | undefined> {
    const method = (init.method ?? "GET").toUpperCase();
    const headers = new Headers(init.headers);
    const content = /^\/api\/files\/v1\/files\/([\w-]+)\/content$/.exec(path);
    const create = method === "POST" && path === "/api/files/v1/files";
    if (!content && !create) return undefined;
    if (method === "PUT") await state.hold;
    const failure = method === "GET" ? undefined : state.fail?.(method);
    if (failure instanceof Response) return failure;
    const key = headers.get("idempotency-key") ?? "";
    let reply = answered.get(key);
    if (!reply) {
      if (content) {
        const id = content[1] ?? "";
        const file = files.get(id);
        if (!file) return problem(404, "urn:stube:problem:not-found", "Not found");
        if (method === "GET") return new Response(file.text, { headers: tag(file) });
        const ifMatch = headers.get("if-match") ?? "";
        state.puts.push({ id, ifMatch, key });
        if (ifMatch !== `"${String(file.version)}"`)
          return problem(412, "urn:stube:problem:precondition-failed", "Precondition failed");
        const { blob } = JSON.parse(init.body as string) as { blob: string };
        file.text = blobs.get(blob) ?? "";
        file.version += 1;
        const body = item(id, file);
        const sent = tag(file);
        reply = () => Response.json(body, { headers: sent });
      } else {
        const body = JSON.parse(init.body as string) as { name: string; parent: string; blob: string };
        state.creates.push(body.name);
        const taken = [...files.values()].some((file) => file.name === body.name);
        const name = taken ? body.name.replace(/(\.\w+)$/, " (1)$1") : body.name;
        const id = pathId(fileId(20 + files.size));
        const file = { name, parent: body.parent, text: blobs.get(body.blob) ?? "", version: 1 };
        files.set(id, file);
        const made = item(id, file);
        reply = () => Response.json(made, { status: 201 });
      }
      answered.set(key, reply);
    }
    if (failure === "lost") throw new TypeError("Failed to fetch");
    return reply();
  }
  const upload: ApiAccess["fetch"] = async (path, init = {}) => {
    const response = await uploading.api.fetch(path, init);
    if (init.method === "PATCH" && response.status === 201) {
      const { blake3 } = (await response.clone().json()) as { blake3: string };
      blobs.set(blake3, await (init.body as Blob).text());
    }
    return response;
  };
  return { ...state, state, route, upload };
}

function open(server = notes()) {
  const el = document.createElement("div");
  document.body.append(el);
  const base = filesContext({
    route: `/folder/${DOCS.id}`,
    api: {
      ...SPACES,
      "GET /api/v1/ui/manifest": { modules: [] },
      ...folder(DOCS, [node(NOTE, "Route.MD"), node(fileId(9), "Other.md")], [node(HOME, "")]),
    },
  });
  const api: ApiAccess = {
    mediaUrl: (path) => `https://stube.test${path}`,
    fetch: async (path, init = {}) =>
      (await server.route(path, init)) ??
      (path.startsWith("/api/v1/uploads") ? server.upload(path, init) : base.api.fetch(path, init)),
  };
  const handle = mount(el, { ...base, api });
  cleanup.push(() => handle.unmount());
  return { el, ctx: base, server, ui: within(el) };
}

async function edit(server = notes()) {
  const win = open(server);
  fireEvent.click(await win.ui.findByText("Route.MD"));
  fireEvent.click(await win.ui.findByRole("button", { name: "Edit note" }));
  const editor = await win.ui.findByDisplayValue("# Start");
  const type = (value: string): void => {
    fireEvent.input(editor, { target: { value } });
  };
  const save = (): HTMLElement => win.ui.getByRole("button", { name: "Save note" });
  return { ...win, editor: editor as HTMLTextAreaElement, type, save };
}

const note = (server: ReturnType<typeof notes>) => server.files.get(pathId(NOTE));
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
      expect(ui.queryByRole("textbox", { name: "Markdown" })).toBeNull();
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
    expect(texts(server)).toEqual([["Route.MD", "# Theirs"], ["Route (1).MD", "# Mine"]]);
    type("# Mine, later");
    fireEvent.click(save());
    expect(await ui.findByText("Saved Route (1).MD.")).toBeTruthy();
    expect(texts(server)).toEqual([["Route.MD", "# Theirs"], ["Route (1).MD", "# Mine, later"]]);
    // Everything is in the folder, so closing leaves no draft behind.
    fireEvent.click(ui.getByRole("button", { name: "Close" }));
    await waitFor(() => {
      expect(ui.queryByRole("textbox", { name: "Markdown" })).toBeNull();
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
      await ui.findByText("Saved Way.md. It was renamed or moved since you opened it."),
    ).toBeTruthy();
  });

  it.each([
    [404, "not-found", "You can no longer open this note."],
    [403, "forbidden", "You can view this note but not change it."],
    [507, "insufficient-storage", "There isn't enough storage space."],
  ] as const)("keeps_the_draft_when_refused with %i", async (status, type_, message) => {
    const { ui, server, type, save } = await edit();
    server.state.fail = () => problem(status, `urn:stube:problem:${type_}`, "Refused");
    type("# Kept");
    fireEvent.click(save());
    expect(
      await ui.findByText(`${message} Nothing was saved. Your text is still here.`),
    ).toBeTruthy();
    expect(texts(server)).toEqual([["Route.MD", "# Start"]]);
    fireEvent.click(ui.getByRole("button", { name: "Close" }));
    fireEvent.click(await ui.findByRole("button", { name: "Resume note" }));
    expect(await ui.findByDisplayValue("# Kept")).toBeTruthy();
  });

  it("saves_a_copy_on_purpose", async () => {
    const { ui, server, type } = await edit();
    type("# Beside");
    fireEvent.click(ui.getByRole("button", { name: "Save a copy" }));
    await waitFor(() => {
      expect(server.creates).toEqual(["Route.MD"]);
    });
    await uploads.idle();
    expect(texts(server)).toEqual([["Route.MD", "# Start"], ["Route (1).MD", "# Beside"]]);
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
      expect(ctx.calls.toast.at(-1)?.message).toContain("Your text is saved as Route (1).MD.");
    });
  });

  it("continues_from_a_new_note", async () => {
    const { ui, el, server } = open();
    await ui.findByText("Route.MD");
    fireEvent.click(within(el).getByRole("button", { name: "New note" }));
    const field = await ui.findByLabelText("Name");
    fireEvent.input(field, { target: { value: "Shopping" } });
    fireEvent.submit(field);
    const editor = await ui.findByRole("textbox", { name: "Markdown" });
    fireEvent.input(editor, { target: { value: "Milk" } });
    uploads.pause();
    fireEvent.click(ui.getByRole("button", { name: "Create note" }));
    fireEvent.click(within(el).getByRole("button", { name: "New note" }));
    const again = await ui.findByRole("textbox", { name: "Markdown" });
    uploads.resume();
    expect(
      await ui.findByText("Shopping.md was created in Docs. Save note now updates it."),
    ).toBeTruthy();
    fireEvent.input(again, { target: { value: "Milk and eggs" } });
    fireEvent.click(ui.getByRole("button", { name: "Save note" }));
    expect(await ui.findByText("Saved Shopping.md.")).toBeTruthy();
    expect(texts(server)).toEqual([["Route.MD", "# Start"], ["Shopping.md", "Milk and eggs"]]);
  });

  it("offers_only_a_copy_without_a_version", async () => {
    const server = notes();
    server.state.etags = false;
    const { ui } = await edit(server);
    expect(ui.queryByRole("button", { name: "Save note" })).toBeNull();
    expect(ui.getByRole("button", { name: "Upload copy" })).toBeTruthy();
  });
});
