import { describe, expect, it } from "vitest";
import { type Request, save, saveCopy } from "../src/note-save.ts";
import { note as texts } from "../src/texts/note-en.ts";
import { fileId, problem } from "./fixtures.ts";
import { BOOK, filled, type NotesServer } from "./notes-server.ts";

const GARDEN = fileId(11);
type Hook = (
  method: string,
  path: string,
  init: RequestInit | undefined,
  go: () => Promise<Response>,
) => Promise<Response>;

function intercept(server: NotesServer, handle: Hook) {
  const { api } = server;
  server.api = {
    ...api,
    fetch: (path, init) =>
      handle((init?.method ?? "GET").toUpperCase(), path, init, () =>
        api.fetch(path, init),
      ),
  };
}

const isPut = (method: string, path: string): boolean =>
  method === "PUT" && path.endsWith("/content");
const isNew = (method: string, path: string): boolean =>
  method === "POST" && path === "/api/files/v1/files";
const lost = (): never => {
  throw new TypeError("Failed to fetch");
};
const proxy = (status: number): Response =>
  new Response("<h1>Bad Gateway</h1>", {
    status,
    headers: { "content-type": "text/plain" },
  });
const replaced = (text: string): Request => ({
  base: { file: GARDEN, etag: '"1"', text: "Beans in May" },
  parent: BOOK,
  name: "Garden.md",
  text,
});

describe("Retrying a note save without an answer", () => {
  it("a_gateway_conflict_keeps_the_key_for_the_same_text", async () => {
    const server = filled();
    const keys: (string | null)[] = [];
    let puts = 0;
    intercept(server, async (method, path, init, go) => {
      if (!isPut(method, path)) return go();
      keys.push(new Headers(init?.headers).get("idempotency-key"));
      puts += 1;
      if (puts === 2)
        return problem(409, "urn:stube:problem:conflict", "Conflict");
      const response = await go();
      if (puts === 1) lost();
      return response;
    });
    const request = replaced("Beans in June");
    expect(await save(server.api, request, texts)).toMatchObject({
      unsure: true,
      unanswered: true,
    });
    expect(await save(server.api, request, texts)).toMatchObject({
      unsure: true,
      unanswered: true,
    });
    const saved = await save(server.api, request, texts);
    expect(saved.written?.base).toMatchObject({
      etag: '"2"',
      text: "Beans in June",
    });
    expect(keys[0]).toEqual(expect.any(String) as unknown);
    expect(keys).toEqual([keys[0], keys[0], keys[0]]);
    expect(server.files.get(GARDEN)).toMatchObject({
      text: "Beans in June",
      version: 2,
    });
    expect(
      server.writes.map(({ key, replay }) => ({
        same: key === keys[0],
        replay,
      })),
    ).toEqual([
      { same: true, replay: false },
      { same: true, replay: true },
    ]);
  });

  it("a_gateway_conflict_on_a_new_note_keeps_the_key", async () => {
    const server = filled();
    const keys: (string | null)[] = [];
    let posts = 0;
    intercept(server, async (method, path, init, go) => {
      if (!isNew(method, path)) return go();
      keys.push(new Headers(init?.headers).get("idempotency-key"));
      posts += 1;
      if (posts === 2)
        return problem(409, "urn:stube:problem:conflict", "Conflict");
      const response = await go();
      if (posts === 1) lost();
      return response;
    });
    const request = {
      parent: BOOK,
      name: "Shopping.md",
      text: "Shopping\nMilk",
    };
    expect(await saveCopy(server.api, request, texts)).toMatchObject({
      unsure: true,
      unanswered: true,
    });
    expect(await saveCopy(server.api, request, texts)).toMatchObject({
      unsure: true,
      unanswered: true,
    });
    const saved = await saveCopy(server.api, request, texts);
    expect(saved.written).toMatchObject({
      name: "Shopping.md",
      copy: fileId(503),
    });
    expect(
      [...server.files.values()].filter(({ name }) => name === "Shopping.md"),
    ).toHaveLength(1);
    expect(keys[0]).toEqual(expect.any(String) as unknown);
    expect(keys).toEqual([keys[0], keys[0], keys[0]]);
    expect(
      server.writes.map(({ key, replay }) => ({
        same: key === keys[0],
        replay,
      })),
    ).toEqual([
      { same: true, replay: false },
      { same: true, replay: true },
    ]);
  });

  it("another_409_is_a_refusal", async () => {
    const server = filled();
    intercept(server, async (method, path, _init, go) =>
      isPut(method, path)
        ? problem(409, "urn:stube:problem:files:name-conflict", "Name taken")
        : go(),
    );
    const report = await save(server.api, replaced("Beans in June"), texts);
    expect(report.message).toContain("Name taken");
    expect(report.unsure).toBeUndefined();
    expect(report.unanswered).toBeUndefined();
    expect(server.files.get(GARDEN)).toMatchObject({
      text: "Beans in May",
      version: 1,
    });
  });

  it.each([502, 408])("a_plain_proxy_%i_replays_a_replace", async (status) => {
    const server = filled();
    let puts = 0;
    intercept(server, async (method, path, _init, go) => {
      const response = await go();
      return isPut(method, path) && puts++ === 0 ? proxy(status) : response;
    });
    const request = replaced("Beans in June");
    expect(await save(server.api, request, texts)).toMatchObject({
      unsure: true,
      unanswered: true,
    });
    const saved = await save(server.api, request, texts);
    expect(saved.written?.base).toMatchObject({
      etag: '"2"',
      text: "Beans in June",
    });
    expect(server.files.get(GARDEN)).toMatchObject({
      text: "Beans in June",
      version: 2,
    });
    expect(server.writes).toHaveLength(2);
    expect(server.writes[0]?.key).toEqual(server.writes[1]?.key);
    expect(server.writes.map(({ replay }) => replay)).toEqual([false, true]);
  });

  it.each([502, 408])("a_plain_proxy_%i_replays_a_new_note", async (status) => {
    const server = filled();
    let creates = 0;
    intercept(server, async (method, path, _init, go) => {
      const response = await go();
      return isNew(method, path) && creates++ === 0 ? proxy(status) : response;
    });
    const request = {
      parent: BOOK,
      name: "Shopping.md",
      text: "Shopping\nMilk",
    };
    expect(await saveCopy(server.api, request, texts)).toMatchObject({
      unsure: true,
      unanswered: true,
    });
    const saved = await saveCopy(server.api, request, texts);
    expect(saved.written).toMatchObject({
      name: "Shopping.md",
      copy: fileId(503),
    });
    expect(
      [...server.files.values()].filter(({ name }) => name === "Shopping.md"),
    ).toHaveLength(1);
    expect(server.writes).toHaveLength(2);
    expect(server.writes[0]?.key).toEqual(server.writes[1]?.key);
    expect(server.writes.map(({ replay }) => replay)).toEqual([false, true]);
  });

  it("an_upload_that_fails_before_a_keyed_write_is_not_unanswered", async () => {
    const server = filled();
    intercept(server, async (method, _path, _init, go) =>
      method === "GET" ? go() : lost(),
    );
    const replace = await save(server.api, replaced("Beans in June"), texts);
    expect(replace).toMatchObject({ unsure: true });
    expect(replace.unanswered).toBeUndefined();
    const copy = await saveCopy(
      server.api,
      {
        parent: BOOK,
        name: "Shopping.md",
        text: "Shopping\nMilk",
      },
      texts,
    );
    expect(copy).toMatchObject({ unsure: true });
    expect(copy.unanswered).toBeUndefined();
    expect(server.writes).toEqual([]);
    expect(
      [...server.files.values()].some(({ name }) => name === "Shopping.md"),
    ).toBe(false);
  });
});
