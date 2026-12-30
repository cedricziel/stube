import { Blob as NodeBlob } from "node:buffer";
import { afterAll, beforeAll, expect, it, vi } from "vitest";
import { find } from "../src/notes/began.ts";
import { hashOf } from "../src/notes/kept.ts";
import { fileId, problem } from "./fixtures.ts";
import { BOOK, notesServer } from "./notes-server.ts";

// jsdom's own has no stream to hash.
beforeAll(() => vi.stubGlobal("Blob", NodeBlob));
afterAll(() => vi.unstubAllGlobals());

const NOTE = fileId(1);
const signal = new AbortController().signal;

function note(text: string, version: number, earlier: [number, string][] = []) {
  const server = notesServer();
  server.files.set(NOTE, { name: "List.md", parent: BOOK, text, version });
  server.earlier.set(NOTE, earlier.map(([number, words]) => ({ version: number, text: words })));
  return server;
}
const from = async (text: string, etag: string) => ({ file: NOTE, etag, hash: await hashOf(text) });

it("a_text_the_server_has_is_saved", async () => {
  const { api } = note("Milk and eggs", 2);
  expect(await find(api, "Milk and eggs", await from("Milk", '"1"'), signal)).toEqual({ kind: "saved" });
});

it("an_unchanged_note_goes_on_from_its_version", async () => {
  const { api, log } = note("Milk", 4);
  const found = { kind: "goes-on", base: { file: NOTE, etag: '"4"', text: "Milk" } };
  expect(await find(api, "Milk and eggs", await from("Milk", '"4"'), signal)).toEqual(found);
  // The version was not known: the text is, so this one is it.
  expect(await find(api, "Milk and eggs", await from("Milk", ""), signal)).toEqual(found);
  expect(log.filter((line) => line.includes("versions"))).toEqual([]);
});

it("a_changed_note_finds_the_text_it_began_from", async () => {
  const { api, log } = note("Bread, Milk", 3, [[2, "Milk"], [1, ""]]);
  expect(await find(api, "Milk and eggs", await from("Milk", '"2"'), signal)).toEqual({
    kind: "goes-on",
    base: { file: NOTE, etag: '"2"', text: "Milk" },
  });
  expect(log.filter((line) => line.includes("versions"))).toHaveLength(1);
  expect(await find(api, "Milk and eggs", await from("Milk", ""), signal)).toEqual({
    kind: "goes-on",
    base: { file: NOTE, etag: "", text: "Milk" },
  });
});

it("a_text_that_a_save_joined_is_never_guessed", async () => {
  const { api } = note("Bread, Milk, Tea", 3, [[2, "Bread, Milk"]]);
  for (const etag of ['"2"', ""])
    expect(await find(api, "Milk and eggs", await from("Milk", etag), signal)).toEqual({
      kind: "goes-on",
      base: { file: NOTE, etag },
    });
});

it("without_the_history_both_texts_are_kept", async () => {
  const server = note("Bread, Milk", 3, [[2, "Milk"]]);
  server.history = false;
  expect(await find(server.api, "Milk and eggs", await from("Milk", '"2"'), signal)).toEqual({
    kind: "goes-on",
    base: { file: NOTE, etag: '"2"' },
  });
});

it("a_gone_note_and_one_without_access_look_the_same", async () => {
  const server = note("Milk", 1);
  server.files.clear();
  const gone = await find(server.api, "Milk and eggs", await from("Milk", '"1"'), signal);
  server.fail = () => problem(403, "urn:stube:problem:forbidden", "Forbidden");
  const denied = await find(server.api, "Milk and eggs", await from("Milk", '"1"'), signal);
  expect(gone).toEqual({ kind: "no-access" });
  expect(denied).toEqual(gone);
});

it.each([
  ["the note", /\/content/],
  ["its history", /\/versions/],
])("without_an_answer_it_is_asked_again: %s", async (_, route) => {
  const server = note("Bread, Milk", 3, [[2, "Milk"]]);
  server.fail = (_method, path) =>
    route.test(path) ? problem(503, "urn:stube:problem:unavailable", "Unavailable") : undefined;
  expect(await find(server.api, "Milk and eggs", await from("Milk", '"2"'), signal)).toEqual({ kind: "later" });
});
