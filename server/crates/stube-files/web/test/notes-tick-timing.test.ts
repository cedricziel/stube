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
import { textOf, write } from "./writing.ts";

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
const until = async (done: () => boolean): Promise<boolean> => {
  for (let i = 0; i < 60 && !done(); i++) {
    await pass(1000);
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
const gardenFiles = (server: NotesServer) =>
  [...server.files.values()]
    .filter(({ name }) => name.startsWith("Garden"))
    .map(({ name, text }) => [name, text])
    .sort();
async function open(change = true) {
  const server = filled();
  server.files.set(GARDEN, {
    name: "Garden.md",
    parent: BOOK,
    text: base,
    version: 1,
  });
  const app = openNotes(server, notePath(GARDEN));
  cleanup.push(() => app.unmount());
  const area = await app.ui.findByRole("textbox", { name: "Text of Garden" });
  await pass(1000);
  if (change) {
    const file = server.files.get(GARDEN);
    if (file) {
      file.text = their;
      file.version += 1;
    }
  }
  const milk = (): HTMLElement =>
    app.ui.getByRole("checkbox", { name: /Milk/ });
  return { ...app, server, area, milk };
}

it("ticked_then_typed_then_unticked_stays_unticked_with_their_text", async () => {
  const { area, server, milk } = await open();
  fireEvent.click(milk());
  await pass(200);
  write(area, textOf(area).replace("Two", "Two MINE"));
  await pass(100);
  fireEvent.click(milk());
  await settle();
  const expected = base
    .replace("Two", "Two MINE")
    .replace("Tail", "Tail THEIRS");
  expect({ page: textOf(area), files: gardenFiles(server) }).toEqual({
    page: expected,
    files: [["Garden.md", expected]],
  });
});

it("ticked_then_same_line_reworded_joins_without_a_copy", async () => {
  const { area, server, milk } = await open();
  fireEvent.click(milk());
  await pass(200);
  write(area, textOf(area).replace("Milk", "Oat Milk"));
  await settle();
  const expected = ticked(their).replace("Milk", "Oat Milk");
  expect({ page: textOf(area), files: gardenFiles(server) }).toEqual({
    page: expected,
    files: [["Garden.md", expected]],
  });
});

it("ticked_typed_unticked_then_closed_stays_unticked_with_their_text", async () => {
  const { area, server, milk, close } = await open();
  fireEvent.click(milk());
  await pass(200);
  write(area, textOf(area).replace("Two", "Two MINE"));
  await pass(100);
  fireEvent.click(milk());
  let shut: boolean | undefined;
  const closing = close().then((yes) => {
    shut = yes;
  });
  expect(await until(() => shut !== undefined)).toBe(true);
  await closing;
  await settle();
  const expected = base
    .replace("Two", "Two MINE")
    .replace("Tail", "Tail THEIRS");
  expect({ shut, files: gardenFiles(server) }).toEqual({
    shut: true,
    files: [["Garden.md", expected]],
  });
});
