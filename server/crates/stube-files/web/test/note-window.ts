/** The page of the note `Route.MD`, for tests of what a person does on it. */
import type { ApiAccess } from "@stube/sdk";
import { fireEvent, within } from "@testing-library/dom";
import { afterEach, beforeEach, expect, vi } from "vitest";
import { mount } from "./mount.ts";
import { pathId } from "../src/api.ts";
import { parseNote } from "../src/note-tree.ts";
import {
  HOME,
  SPACES,
  filesContext,
  folder,
  folderId,
  node,
  nodePath,
} from "./fixtures.ts";
import { DOCS, NOTE, notes } from "./note-server.ts";
// Loaded when needed in the page; here before the first test, whose waiting time they would use up.
import "../src/NoteTools.svelte";
import "../src/NoteView.svelte";
import "../src/notes/NotePane.svelte";
import { write } from "./writing.ts";

export const NOTES = folderId(70);
const cleanup: (() => unknown)[] = [];
beforeEach(() => {
  // jsdom has no workers.
  vi.stubGlobal(
    "Worker",
    class {
      onmessage?: (event: MessageEvent) => void;
      postMessage(text: string): void {
        queueMicrotask(() =>
          this.onmessage?.(
            new MessageEvent("message", { data: parseNote(text) }),
          ),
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
export function open(
  may: readonly string[],
  parent: string | null = DOCS.id,
  api: Record<string, unknown> = {},
  route = `/file/${NOTE}`,
) {
  const server = notes();
  const el = document.createElement("div");
  document.body.append(el);
  const base = filesContext({
    route,
    api: {
      ...SPACES,
      "GET /api/v1/ui/manifest": { modules: [] },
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
    (path.startsWith("/api/v1/uploads")
      ? server.upload(path, init)
      : base.api.fetch(path, init));
  // The context's route is read anew by each page, so it is not copied.
  const ctx = Object.create(base, {
    api: { value: { ...base.api, fetch } },
  }) as typeof base;
  const handle = mount(el, ctx);
  cleanup.push(() => handle.unmount());
  const file = server.files.get(pathId(NOTE));
  if (!file) throw new Error("no note");
  return { el, ctx: base, server, file, ui: within(el) };
}

export const FOLDER = folder(DOCS, [node(NOTE, "Route.MD")], [node(HOME, "")]);

/** Writes in the dialog that the file list opens. */
export async function editInList(win: ReturnType<typeof open>, text: string) {
  fireEvent.click(await win.ui.findByText("Route.MD"));
  fireEvent.click(await win.ui.findByRole("button", { name: "Edit note" }));
  return edit(win, text);
}

/** Writes in the page of the note. */
export async function edit(
  win: Pick<ReturnType<typeof open>, "ui">,
  text: string,
) {
  const editor = await win.ui.findByRole("textbox", { name: /^Text of/ });
  write(editor, text);
  return editor;
}
