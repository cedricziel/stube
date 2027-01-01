import { undo } from "@codemirror/commands";
import { EditorView } from "@codemirror/view";
import { fireEvent } from "@testing-library/dom";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import "../src/notes/join.ts";
import { fileId } from "./fixtures.ts";
import {
  BOOK,
  filled,
  type NotesServer,
  notePath,
  openNotes,
} from "./notes-server.ts";
import { parseInPage } from "./parse-in-page.ts";
import { textOf } from "./writing.ts";

const GARDEN = fileId(11);
const base = "- [ ] Milk\n\nOne\n\nTwo\n\nMiddle\n\nTail";
const their = base.replace("Tail", "Tail THEIRS");
const ticked = (text: string): string => text.replace("[ ]", "[x]");
const cleanup: (() => unknown)[] = [];
beforeAll(parseInPage);
beforeEach(() => {
  vi.useFakeTimers({
    toFake: ["setTimeout", "clearTimeout", "Date"],
    shouldAdvanceTime: true,
  });
});
afterEach(async () => {
  vi.useRealTimers();
  for (const off of cleanup.splice(0)) await off();
  document.body.replaceChildren();
});
const pass = (ms: number): Promise<unknown> => vi.advanceTimersByTimeAsync(ms);
const settle = async (): Promise<void> => {
  for (let i = 0; i < 20; i++) {
    await pass(500);
    await new Promise((resolve) => setImmediate(resolve));
  }
};
const gardenFiles = (server: NotesServer) =>
  [...server.files.values()]
    .filter(({ name }) => name.startsWith("Garden"))
    .map(({ name, text }) => [name, text])
    .sort();

it("shows_saved_newer_text_after_undoing_typing_while_a_tick_reads_it", async () => {
  const server = filled();
  server.files.set(GARDEN, {
    name: "Garden.md",
    parent: BOOK,
    text: base,
    version: 1,
  });
  let gate: Promise<void> | undefined;
  let free = (): void => undefined;
  let held = 0;
  const { api } = server;
  server.api = {
    ...api,
    fetch: async (path, init = {}) => {
      const read =
        (init.method ?? "GET").toUpperCase() === "GET" &&
        path.endsWith("/content");
      const response = await api.fetch(path, init);
      if (gate && read) {
        held += 1;
        await gate;
      }
      return response;
    },
  };
  const app = openNotes(server, notePath(GARDEN));
  cleanup.push(() => app.unmount());
  const area = await app.ui.findByRole("textbox", { name: "Text of Garden" });
  const view = EditorView.findFromDOM(area);
  if (!view) throw new Error("no editor");
  await pass(1000);
  gate = new Promise<void>((resolve) => {
    free = resolve;
  });
  const file = server.files.get(GARDEN);
  if (file) {
    file.text = their;
    file.version = 2;
  }
  fireEvent.click(app.ui.getByRole("checkbox", { name: /Milk/ }));
  await pass(300);
  view.dispatch({
    changes: { from: view.state.doc.length, insert: " MINE" },
    userEvent: "input.type",
  });
  await pass(300);
  undo(view);
  expect(textOf(area)).toBe(ticked(base));
  await pass(10_000);
  expect(held).toBe(1);
  free();
  gate = undefined;
  await pass(120_000);
  await settle();
  const expected = ticked(their);
  expect({
    page: textOf(area),
    status: app.el.querySelector(".said")?.textContent,
    files: gardenFiles(server),
  }).toEqual({
    page: expected,
    status: "Saved",
    files: [["Garden.md", expected]],
  });
});
