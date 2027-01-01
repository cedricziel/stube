import { Blob as NodeBlob } from "node:buffer";
import { afterAll, beforeAll, expect, it, vi } from "vitest";
import { save } from "../src/note-save.ts";
import { find } from "../src/notes/began.ts";
import { hashOf } from "../src/notes/kept.ts";
import { note as texts } from "../src/texts/note-en.ts";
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
  server.earlier.set(
    NOTE,
    earlier.map(([number, words]) => ({ version: number, text: words })),
  );
  return server;
}
const from = async (text: string, etag: string) => ({
  file: NOTE,
  etag,
  hash: await hashOf(text),
});

it("a_text_the_server_has_is_saved", async () => {
  const { api } = note("Milk and eggs", 2);
  expect(
    await find(api, "Milk and eggs", await from("Milk", '"1"'), signal),
  ).toEqual({ kind: "saved" });
});

it("an_unchanged_note_goes_on_from_its_version", async () => {
  const { api, log } = note("Milk", 4);
  const found = {
    kind: "goes-on",
    base: { file: NOTE, etag: '"4"', text: "Milk" },
  };
  expect(
    await find(api, "Milk and eggs", await from("Milk", '"4"'), signal),
  ).toEqual(found);
  // The version was not known: the text is, so this one is it.
  expect(
    await find(api, "Milk and eggs", await from("Milk", ""), signal),
  ).toEqual(found);
  expect(log.filter((line) => line.includes("versions"))).toEqual([]);
});

it("a_changed_note_finds_the_text_it_began_from", async () => {
  const { api, log } = note("Bread, Milk", 3, [
    [2, "Milk"],
    [1, ""],
  ]);
  expect(
    await find(api, "Milk and eggs", await from("Milk", '"2"'), signal),
  ).toEqual({
    kind: "goes-on",
    base: { file: NOTE, etag: '"2"', text: "Milk" },
  });
  expect(log.filter((line) => line.includes("versions"))).toHaveLength(1);
  expect(
    await find(api, "Milk and eggs", await from("Milk", ""), signal),
  ).toEqual({
    kind: "goes-on",
    base: { file: NOTE, etag: "", text: "Milk" },
  });
});

it("a_text_that_a_save_joined_is_never_guessed", async () => {
  const { api } = note("Bread, Milk, Tea", 3, [[2, "Bread, Milk"]]);
  for (const etag of ['"2"', ""])
    expect(
      await find(api, "Milk and eggs", await from("Milk", etag), signal),
    ).toEqual({
      kind: "goes-on",
      base: { file: NOTE, etag: "" },
    });
});

it.each(['"2"', '"1"', ""])(
  "a_save_never_replaces_a_text_that_was_joined: %s",
  async (etag) => {
    const { api, files } = note("Bread, Milk", 2, [[1, "Bread"]]);
    const found = await find(
      api,
      "Milk and eggs",
      await from("Milk", etag),
      signal,
    );
    if (found.kind !== "goes-on") throw new Error(found.kind);
    // Joining would need the text it began from.
    const join = () => Promise.reject(new Error("Nothing to join"));
    await save(
      api,
      {
        base: found.base,
        parent: BOOK,
        name: "List.md",
        text: "Milk and eggs",
        join,
      },
      texts,
    );
    expect([...files.values()].map((one) => one.text).sort()).toEqual([
      "Bread, Milk",
      "Milk and eggs",
    ]);
    expect(files.get(NOTE)?.text).toBe("Bread, Milk");
  },
);

it("without_the_history_both_texts_are_kept", async () => {
  const server = note("Bread, Milk", 3, [[2, "Milk"]]);
  server.history = false;
  expect(
    await find(server.api, "Milk and eggs", await from("Milk", '"2"'), signal),
  ).toEqual({
    kind: "goes-on",
    base: { file: NOTE, etag: "" },
  });
});

it("a_gone_note_and_one_without_access_look_the_same", async () => {
  const server = note("Milk", 1);
  server.files.clear();
  const gone = await find(
    server.api,
    "Milk and eggs",
    await from("Milk", '"1"'),
    signal,
  );
  server.fail = () => problem(403, "urn:stube:problem:forbidden", "Forbidden");
  const denied = await find(
    server.api,
    "Milk and eggs",
    await from("Milk", '"1"'),
    signal,
  );
  expect(gone).toEqual({ kind: "no-access" });
  expect(denied).toEqual(gone);
});

it.each([
  ["the note", /\/content/],
  ["its history", /\/versions/],
])("without_an_answer_it_is_asked_again: %s", async (_, route) => {
  const server = note("Bread, Milk", 3, [[2, "Milk"]]);
  server.fail = (_method, path) =>
    route.test(path)
      ? problem(503, "urn:stube:problem:unavailable", "Unavailable")
      : undefined;
  expect(
    await find(server.api, "Milk and eggs", await from("Milk", '"2"'), signal),
  ).toEqual({ kind: "later" });
});
