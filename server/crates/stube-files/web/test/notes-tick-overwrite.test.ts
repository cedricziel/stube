import { fireEvent } from "@testing-library/dom";
import { afterEach, beforeAll, beforeEach, expect, it, vi } from "vitest";
import { fileId } from "./fixtures.ts";
import {
  BOOK,
  filled,
  type NotesServer,
  notePath,
  openNotes,
} from "./notes-server.ts";
import { parseInPage } from "./parse-in-page.ts";
import { textOf, write } from "./writing.ts";
import "../src/notes/join.ts";

const GARDEN = fileId(11);
const base = "- [ ] Milk\n\nOne\n\nTwo\n\nMiddle\n\nTail";
const theirTail = base.replace("Tail", "Tail THEIRS");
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
const until = async (done: () => boolean): Promise<boolean> => {
  for (let i = 0; i < 60 && !done(); i++) {
    await pass(500);
    await new Promise((resolve) => setImmediate(resolve));
  }
  return done();
};
const settle = async (): Promise<void> => {
  for (let i = 0; i < 30; i++) {
    await pass(500);
    await new Promise((resolve) => setImmediate(resolve));
  }
};
const garden = (): NotesServer => {
  const server = filled();
  server.files.set(GARDEN, {
    name: "Garden.md",
    parent: BOOK,
    text: base,
    version: 1,
  });
  return server;
};
const change = (server: NotesServer, text: string): void => {
  const file = server.files.get(GARDEN);
  if (file) {
    file.text = text;
    file.version += 1;
  }
};
const files = (server: NotesServer) =>
  [...server.files.values()]
    .filter(({ name }) => name.startsWith("Garden"))
    .map(({ name, text }) => [name, text])
    .sort();
async function open(server: NotesServer) {
  const app = openNotes(server, notePath(GARDEN));
  cleanup.push(() => app.unmount());
  await app.ui.findByRole("textbox", { name: "Text of Garden" });
  await pass(1000);
  return app;
}
const area = (ui: ReturnType<typeof openNotes>["ui"]): HTMLElement =>
  ui.getByRole("textbox");
const milk = (ui: ReturnType<typeof openNotes>["ui"]): HTMLElement =>
  ui.getByRole("checkbox", { name: /Milk/ });

it("keeps_their_change_when_typing_after_a_skipped_read", async () => {
  const server = garden();
  let gate: Promise<void> | undefined;
  let free = (): void => undefined;
  let reading = 0;
  const { api } = server;
  server.api = {
    ...api,
    fetch: async (path, init = {}) => {
      const read =
        (init.method ?? "GET").toUpperCase() === "GET" &&
        path.endsWith("/content");
      const response = await api.fetch(path, init);
      if (gate && read) {
        reading += 1;
        await gate;
      }
      return response;
    },
  };
  const { ui } = await open(server);
  gate = new Promise<void>((resolve) => {
    free = resolve;
  });
  change(server, theirTail);
  expect(await until(() => reading > 0)).toBe(true);
  fireEvent.click(milk(ui));
  free();
  gate = undefined;
  await pass(300);
  write(area(ui), textOf(area(ui)).replace("Two", "Two MINE"));
  await settle();
  const both = ticked(theirTail).replace("Two", "Two MINE");
  expect({ page: textOf(area(ui)), files: files(server) }).toEqual({
    page: both,
    files: [["Garden.md", both]],
  });
});

it("keeps_their_change_when_typing_after_a_tick_is_saved", async () => {
  const server = garden();
  const { ui } = await open(server);
  change(server, theirTail);
  fireEvent.click(milk(ui));
  await pass(300);
  write(area(ui), textOf(area(ui)).replace("Two", "Two MINE"));
  await settle();
  const both = ticked(theirTail).replace("Two", "Two MINE");
  expect({ page: textOf(area(ui)), files: files(server) }).toEqual({
    page: both,
    files: [["Garden.md", both]],
  });
});

it("keeps_their_change_when_closing_after_a_tick_and_typing", async () => {
  const server = garden();
  const { ui, close } = await open(server);
  change(server, theirTail);
  fireEvent.click(milk(ui));
  await pass(300);
  write(area(ui), textOf(area(ui)).replace("Two", "Two MINE"));
  let shut: boolean | undefined;
  const closing = close().then((yes) => {
    shut = yes;
  });
  expect(await until(() => shut !== undefined)).toBe(true);
  await closing;
  await settle();
  const both = ticked(theirTail).replace("Two", "Two MINE");
  expect({ shut, files: files(server) }).toEqual({
    shut: true,
    files: [["Garden.md", both]],
  });
});

it("keeps_both_when_their_change_and_typing_after_a_tick_conflict", async () => {
  const server = garden();
  const { ui } = await open(server);
  change(server, base.replace("Two", "Two THEIRS"));
  fireEvent.click(milk(ui));
  await pass(300);
  write(area(ui), textOf(area(ui)).replace("Two", "Two MINE"));
  await settle();
  expect(files(server)).toEqual([
    ["Garden (1).md", ticked(base).replace("Two", "Two MINE")],
    ["Garden.md", ticked(base).replace("Two", "Two THEIRS")],
  ]);
});
