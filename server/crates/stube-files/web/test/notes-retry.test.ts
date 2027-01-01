import { fireEvent } from "@testing-library/dom";
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { pathId } from "../src/api.ts";
import { type Request, save } from "../src/note-save.ts";
import { Desk, type Draft, join } from "../src/notes/desk.ts";
import { PAUSE_MS } from "../src/notes/pace.ts";
import { note as texts } from "../src/texts/note-en.ts";
import { fileId, problem } from "./fixtures.ts";
import {
  BOOK,
  filled,
  notePath,
  type NotesServer,
  openNotes,
} from "./notes-server.ts";
import { parseInPage } from "./parse-in-page.ts";
import { textOf, write } from "./writing.ts";

const GARDEN = fileId(11);
const MAY = "Beans in May\n\nWater daily";
const JUNE = "Beans in June\n\nWater daily";
const JULY = "Beans in July\n\nWater daily";
const SHOP = "Shopping\n\nMilk\n\nBread";
const SHOP_MINE = SHOP.replace("Milk", "Milk and eggs");
const SHOP_THEIRS = SHOP.replace("Bread", "Bread THEIRS");
const SHOP_WANT = SHOP_MINE.replace("Bread", "Bread THEIRS");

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
const full = (): Response =>
  problem(507, "urn:stube:problem:insufficient-storage", "Full");
const garden = (server: NotesServer, text = MAY, version = 1): void => {
  server.files.set(GARDEN, { name: "Garden.md", parent: BOOK, text, version });
};
const fresh = (text = MAY): NotesServer => {
  const server = filled();
  garden(server, text);
  return server;
};
const newDesk = (server: NotesServer): Desk => new Desk(server.api, texts);
const at = (server: NotesServer, id = GARDEN) => server.files.get(id);
const expectFile = (
  server: NotesServer,
  text: string,
  version: number,
): void => {
  expect(at(server)).toMatchObject({ text, version });
};
const shopping = (server: NotesServer) =>
  [...server.files.values()].filter(({ name }) => name.startsWith("Shopping"));
const expectShopping = (
  server: NotesServer,
  text: string,
  version: number,
): void => {
  expect(
    shopping(server).map(({ name, text: body, version: v }) => [name, body, v]),
  ).toEqual([["Shopping.md", text, version]]);
};
const draft = (
  text: string,
  base: Draft["base"] = { file: GARDEN, etag: '"1"', text: MAY },
): Draft => ({
  base,
  book: BOOK,
  parent: BOOK,
  name: "Garden.md",
  text,
});
const note = (text: string): Draft => ({
  base: undefined,
  book: BOOK,
  parent: BOOK,
  name: "Shopping.md",
  text,
});

function losePut(server: NotesServer): void {
  let n = 0;
  intercept(server, async (method, path, _init, go) => {
    const response = await go();
    if (isPut(method, path) && ++n === 1) lost();
    return response;
  });
}

function loseNewNote(server: NotesServer): void {
  let n = 0;
  intercept(server, async (method, path, _init, go) => {
    const response = await go();
    if (isNew(method, path) && n++ === 0) lost();
    return response;
  });
}

describe("Continuing after a lost reply", () => {
  it("joins_another_persons_line", async () => {
    const server = fresh();
    losePut(server);
    const desk = newDesk(server);
    await desk.save(GARDEN, draft(JUNE));
    garden(server, "Beans in June\n\nWater twice daily", 3);
    const saved = await desk.save(
      GARDEN,
      draft("Beans in June and July\n\nWater daily"),
    );
    expect(saved.written?.base?.text).toBe(
      "Beans in June and July\n\nWater twice daily",
    );
    expectFile(server, "Beans in June and July\n\nWater twice daily", 4);
    expect(server.files.size).toBe(3);
  });

  it("a_queued_save_keeps_the_line_the_first_joined", async () => {
    const old = "Beans in May\n\nWater daily\n\nPeas";
    const server = fresh(old);
    garden(server, old.replace("Peas", "Peas THEIRS"), 2);
    const base = { file: GARDEN, etag: '"1"', text: old };
    const desk = newDesk(server);
    const first = desk.save(
      GARDEN,
      draft("Beans in June\n\nWater daily\n\nPeas", base),
    );
    const second = desk.save(
      GARDEN,
      draft("Beans in July\n\nWater daily\n\nPeas", base),
    );
    await Promise.all([first, second]);
    expectFile(server, "Beans in July\n\nWater daily\n\nPeas THEIRS", 4);
    expect(server.files.size).toBe(3);
  });

  it("a_lost_reconcile_that_joined_their_line_keeps_it", async () => {
    const server = filled();
    let creates = 0;
    let puts = 0;
    let blind = true;
    intercept(server, async (method, path, _init, go) => {
      if (blind && method === "GET" && path.endsWith("/content") && creates > 0)
        lost();
      const response = await go();
      if (isNew(method, path) && creates++ === 0) lost();
      if (isPut(method, path) && response.ok && puts++ === 0) lost();
      return response;
    });
    const desk = newDesk(server);
    await desk.save("n", note("Shopping\n\nMilk\n\nBread"));
    expect(
      await desk.save("n", note("Shopping\n\nMilk and eggs\n\nBread")),
    ).toMatchObject({
      unsure: true,
    });
    blind = false;
    const file = [...server.files.values()].find(
      ({ name }) => name === "Shopping.md",
    );
    if (file) {
      file.text = "Shopping\n\nMilk\n\nBread THEIRS";
      file.version = 2;
    }
    expect(
      await desk.save("n", note("Shopping\n\nMilk and eggs\n\nBread")),
    ).toMatchObject({
      unsure: true,
    });
    const saved = await desk.save(
      "n",
      note("Shopping\n\nMilk and ten eggs\n\nBread"),
    );
    expect(saved.written?.base?.text).toBe(
      "Shopping\n\nMilk and ten eggs\n\nBread THEIRS",
    );
    expectShopping(server, "Shopping\n\nMilk and ten eggs\n\nBread THEIRS", 4);
  });

  it("a_successful_save_does_not_keep_its_base", async () => {
    const server = fresh();
    const desk = newDesk(server);
    await desk.save(GARDEN, draft(JUNE));
    expectFile(server, JUNE, 2);
    const stale = { file: GARDEN, etag: '"1"', text: MAY };
    const saved = await desk.save(
      GARDEN,
      draft("Beans in July\n\nWater daily", stale),
    );
    expect(saved.written?.copy).toEqual(expect.any(String) as unknown);
    expectFile(server, JUNE, 2);
    expect(server.files.size).toBe(4);
  });

  it("a_queued_new_note_joins_their_other_line", async () => {
    const old = "Shopping\n\nMilk\n\nBread";
    const mine = old.replace("Milk", "Milk and eggs");
    const server = filled();
    let puts = 0;
    intercept(server, async (method, path, _init, go) => {
      if (isPut(method, path) && puts++ === 0) {
        const file = [...server.files.values()].find(
          ({ name }) => name === "Shopping.md",
        );
        if (file) {
          file.text = old.replace("Bread", "Bread THEIRS");
          file.version += 1;
        }
      }
      return go();
    });
    const desk = newDesk(server);
    const first = desk.save("n", note(old));
    const second = desk.save("n", note(mine));
    await Promise.all([first, second]);
    expectShopping(server, mine.replace("Bread", "Bread THEIRS"), 3);
  });

  it("a_queued_new_note_without_a_version_reconciles", async () => {
    const old = "Shopping\n\nMilk\n\nBread";
    const mine = old.replace("Milk", "Milk and eggs");
    const server = filled();
    let creates = 0;
    intercept(server, async (method, path, _init, go) => {
      const response = await go();
      if (isNew(method, path) && creates++ === 0) {
        const file = [...server.files.values()].find(
          ({ name }) => name === "Shopping.md",
        );
        if (file) {
          file.text = old.replace("Bread", "Bread THEIRS");
          file.version += 1;
        }
      }
      return response;
    });
    const desk = newDesk(server);
    const first = desk.save("n", note(old));
    const second = desk.save("n", note(mine));
    await Promise.all([first, second]);
    expectShopping(server, mine.replace("Bread", "Bread THEIRS"), 3);
  });

  it("keeps_both_when_the_same_line_conflicts", async () => {
    const server = fresh();
    losePut(server);
    const desk = newDesk(server);
    await desk.save(GARDEN, draft(JUNE));
    garden(server, "Beans in August\n\nWater daily", 3);
    const saved = await desk.save(
      GARDEN,
      draft("Beans in June and July\n\nWater daily"),
    );
    expect(saved.written?.copy).toEqual(expect.any(String) as unknown);
    expectFile(server, "Beans in August\n\nWater daily", 3);
    expect(
      [...server.files.values()]
        .filter(({ name }) => name.startsWith("Garden ("))
        .map(({ text }) => text),
    ).toEqual(["Beans in June and July\n\nWater daily"]);
    expect(server.files.size).toBe(4);
  });

  it("another_editor_does_not_settle_a_lost_reply", async () => {
    const server = fresh();
    losePut(server);
    const anna = newDesk(server);
    const ben = newDesk(server);
    await anna.save(GARDEN, draft(JUNE));
    const saved = await ben.save(GARDEN, draft(JULY));
    expectFile(server, JUNE, 2);
    expect(saved.written).toMatchObject({
      copy: fileId(503),
      name: "Garden (1).md",
      base: { text: JULY },
    });
    expect(server.files.size).toBe(4);
  });

  it("keeps_the_base_through_503_and_no_space", async () => {
    const server = fresh();
    let puts = 0;
    intercept(server, async (method, path, _init, go) => {
      if (!isPut(method, path)) return go();
      puts += 1;
      if (puts === 3) return problem(503, "urn:stube:problem:unavailable");
      if (puts === 4) return full();
      const response = await go();
      if (puts === 1) lost();
      return response;
    });
    const desk = newDesk(server);
    await desk.save(GARDEN, draft(JUNE));
    expect(await desk.save(GARDEN, draft(JULY))).toMatchObject({
      unsure: true,
    });
    expect(await desk.save(GARDEN, draft(JULY))).toMatchObject({ later: true });
    const saved = await desk.save(GARDEN, draft(JULY));
    expect(saved.written?.base).toMatchObject({ etag: '"3"', text: JULY });
    expectFile(server, JULY, 3);
    expect(server.files.size).toBe(3);
  });

  it("keeps_a_new_note_through_no_space", async () => {
    const server = filled();
    let puts = 0;
    let creates = 0;
    intercept(server, async (method, path, _init, go) => {
      if (isPut(method, path) && puts++ === 0) return full();
      const response = await go();
      if (isNew(method, path) && creates++ === 0) lost();
      return response;
    });
    const desk = newDesk(server);
    await desk.save("n", note("Shopping\nMilk"));
    expect(await desk.save("n", note("Shopping\nMilk and eggs"))).toMatchObject(
      { later: true },
    );
    const saved = await desk.save("n", note("Shopping\nMilk and eggs"));
    expect(saved.written?.base?.text).toBe("Shopping\nMilk and eggs");
    expectShopping(server, "Shopping\nMilk and eggs", 2);
  });

  it("a_saved_new_note_joins_their_other_line_after_more_typing", async () => {
    const server = filled();
    const desk = newDesk(server);
    const old = "Shopping\n\nMilk\n\nBread";
    const first = await desk.save("n", note(old));
    const base = first.written?.base;
    expect(base).toBeDefined();
    const file = [...server.files.values()].find(
      ({ name }) => name === "Shopping.md",
    );
    if (!file) throw new Error("no Shopping.md");
    file.text = old.replace("Bread", "Bread THEIRS");
    file.version = 2;
    const mine = old.replace("Milk", "Milk and ten eggs");
    const saved = await desk.save("n", { ...note(mine), base });
    expect(saved.written?.base?.text).toBe(
      mine.replace("Bread", "Bread THEIRS"),
    );
    expectShopping(server, mine.replace("Bread", "Bread THEIRS"), 3);
  });

  it("joins_a_new_note_that_somebody_else_changed", async () => {
    const server = filled();
    loseNewNote(server);
    const desk = newDesk(server);
    await desk.save("n", note("Shopping\n\nMilk\n\nBread"));
    const file = [...server.files.values()].find(
      ({ name }) => name === "Shopping.md",
    );
    if (file) {
      file.text = "Shopping\n\nMilk\n\nBread and jam";
      file.version = 2;
    }
    const saved = await desk.save(
      "n",
      note("Shopping on Friday\n\nMilk\n\nBread"),
    );
    expect(saved.written?.base?.text).toBe(
      "Shopping on Friday\n\nMilk\n\nBread and jam",
    );
    expectShopping(server, "Shopping on Friday\n\nMilk\n\nBread and jam", 3);
  });

  it("a_refused_reconcile_after_a_lost_reply_keeps_the_text", async () => {
    const server = filled();
    loseNewNote(server);
    const desk = newDesk(server);
    await desk.save("n", note(SHOP));
    const file = [...server.files.values()].find(
      ({ name }) => name === "Shopping.md",
    );
    expect(file).toBeTruthy();
    if (file) {
      file.text = SHOP_THEIRS;
      file.version = 2;
    }
    server.fail = (method, path) =>
      method === "GET" && path.endsWith("/content")
        ? problem(403, "urn:stube:problem:forbidden", "Forbidden")
        : undefined;
    const denied = await desk.save("n", note(SHOP_MINE));
    expect(denied.written).toBeUndefined();
    expect(denied.unsure).toBeUndefined();
    expect(denied.message).toContain(
      "You can view this note but not change it.",
    );
    expect(await desk.left("n")).toMatchObject({ text: SHOP_MINE });
    expectShopping(server, SHOP_THEIRS, 2);
    server.fail = undefined;
    const saved = await desk.save("n", note(SHOP_MINE));
    expect(saved.written?.base?.text).toBe(SHOP_WANT);
    expectShopping(server, SHOP_WANT, 3);
    expect(server.files.size).toBe(4);
  });

  it("reconciles_after_a_lost_reply_without_a_version", async () => {
    const server = fresh();
    let puts = 0;
    let failRead = false;
    intercept(server, async (method, path, _init, go) => {
      if (failRead && method === "GET" && path.endsWith("/content")) lost();
      const response = await go();
      if (isPut(method, path) && ++puts === 1) lost();
      return response;
    });
    server.etags = false;
    const desk = newDesk(server);
    await desk.save(GARDEN, draft(JUNE));
    server.etags = true;
    failRead = true;
    expect(await desk.save(GARDEN, draft(JULY))).toMatchObject({
      unsure: true,
    });
    expectFile(server, JUNE, 2);
    failRead = false;
    const saved = await desk.save(GARDEN, draft(JULY));
    expect(saved.written?.base).toMatchObject({ etag: '"3"', text: JULY });
    expectFile(server, JULY, 3);
    expect(server.files.size).toBe(3);
  });

  it("replays_a_lost_reconcile_reply_before_newer_text", async () => {
    const server = filled();
    let creates = 0;
    let puts = 0;
    let blind = true;
    intercept(server, async (method, path, _init, go) => {
      if (blind && method === "GET" && path.endsWith("/content") && creates > 0)
        lost();
      const response = await go();
      if (isNew(method, path) && creates++ === 0) lost();
      if (isPut(method, path) && puts++ === 0) lost();
      return response;
    });
    const desk = newDesk(server);
    await desk.save("n", note("Shopping\nMilk"));
    expect(await desk.save("n", note("Shopping\nMilk and eggs"))).toMatchObject(
      { unsure: true },
    );
    blind = false;
    expect(await desk.save("n", note("Shopping\nMilk and eggs"))).toMatchObject(
      { unsure: true },
    );
    const saved = await desk.save("n", note("Shopping\nMilk and ten eggs"));
    expect(saved.written?.base?.text).toBe("Shopping\nMilk and ten eggs");
    await desk.save("n", note("Shopping\nMilk and ten eggs"));
    expectShopping(server, "Shopping\nMilk and ten eggs", 3);
  });

  it("does_not_send_text_offline_after_a_replay", async () => {
    const server = fresh();
    let puts = 0;
    let down = false;
    intercept(server, async (method, path, _init, go) => {
      if (down && method !== "GET") lost();
      const response = await go();
      if (isPut(method, path)) {
        puts += 1;
        if (puts === 1) lost();
        if (puts === 2) down = true;
      }
      return response;
    });
    const desk = newDesk(server);
    await desk.save(GARDEN, draft(JUNE));
    expect(
      await desk.save(GARDEN, draft("SECRET\n\nWater daily")),
    ).toMatchObject({
      unsure: true,
    });
    down = false;
    const saved = await desk.save(GARDEN, draft(JULY));
    expect(saved.written?.base?.text).toBe(JULY);
    expectFile(server, JULY, 3);
    expect(server.writes.map(({ text }) => text)).not.toContain(
      "SECRET\n\nWater daily",
    );
  });

  it("discarding_clears_an_unanswered_save", async () => {
    const server = fresh();
    let lose = true;
    intercept(server, async (method, path, _init, go) => {
      if (lose && isPut(method, path)) {
        lose = false;
        lost();
      }
      return go();
    });
    const desk = newDesk(server);
    expect(await desk.save(GARDEN, draft(JUNE))).toMatchObject({
      unanswered: true,
    });
    desk.drop(GARDEN);
    const saved = await desk.save(GARDEN, draft(JULY));
    expect(saved.written?.base?.text).toBe(JULY);
    expectFile(server, JULY, 2);
    expect(server.writes.map(({ text }) => text)).not.toContain(JUNE);
  });

  it("discarding_clears_a_delayed_unanswered_save", async () => {
    const server = fresh();
    let reject: (() => void) | undefined;
    let started = (): void => undefined;
    const reached = new Promise<void>((resolve) => {
      started = resolve;
    });
    intercept(server, async (method, path, _init, go) => {
      if (isPut(method, path) && reject === undefined)
        return new Promise<Response>((_, no) => {
          reject = () => {
            no(new TypeError("Failed to fetch"));
          };
          started();
        });
      return go();
    });
    const desk = newDesk(server);
    const saving = desk.save(GARDEN, draft(JUNE));
    await reached;
    desk.drop(GARDEN);
    reject?.();
    expect(await saving).toMatchObject({ unanswered: true });
    const saved = await desk.save(GARDEN, draft(JULY));
    expect(saved.written?.base?.text).toBe(JULY);
    expectFile(server, JULY, 2);
    expect(server.writes.map(({ text }) => text)).toEqual([JULY]);
  });

  it("discarding_clears_a_reconcile_after_a_lost_reply", async () => {
    const server = filled();
    let creates = 0;
    let dropped = false;
    const active: { desk?: Desk } = {};
    intercept(server, async (method, path, _init, go) => {
      if (isPut(method, path) && !dropped) {
        dropped = true;
        active.desk?.drop("n");
        lost();
      }
      const response = await go();
      if (isNew(method, path) && creates++ === 0) lost();
      return response;
    });
    const desk = newDesk(server);
    active.desk = desk;
    await desk.save("n", note(SHOP));
    const file = [...server.files.values()].find(
      ({ name }) => name === "Shopping.md",
    );
    expect(file).toBeTruthy();
    if (file) {
      file.text = SHOP_THEIRS;
      file.version = 2;
    }
    expect(await desk.save("n", note(SHOP_MINE))).toMatchObject({
      unsure: true,
    });
    expect(dropped).toBe(true);
    expect(await desk.left("n")).toBeUndefined();
    expectShopping(server, SHOP_THEIRS, 2);
    const later = "Shopping later\n\nMilk\n\nBread";
    const saved = await desk.save("n", note(later));
    expect(saved.written?.base?.text).toBe(later);
    expect(
      [...server.files.values()]
        .filter(({ name }) => name.startsWith("Shopping"))
        .map(({ name, text }) => [name, text])
        .sort(),
    ).toEqual([
      ["Shopping (1).md", later],
      ["Shopping.md", SHOP_THEIRS],
    ]);
    expect(server.writes.map(({ text }) => text)).not.toContain(SHOP_MINE);
  });

  it("a_newer_pane_base_drops_the_old_attempt", async () => {
    const server = fresh();
    losePut(server);
    const desk = newDesk(server);
    await desk.save(GARDEN, draft(JUNE));
    garden(server, "Beans in August\n\nWater daily", 3);
    const saved = await desk.save(
      GARDEN,
      draft("Beans in September\n\nWater daily", {
        file: GARDEN,
        etag: '"3"',
        text: "Beans in August\n\nWater daily",
      }),
    );
    expect(saved.written?.base).toMatchObject({
      etag: '"4"',
      text: "Beans in September\n\nWater daily",
    });
    expectFile(server, "Beans in September\n\nWater daily", 4);
    expect(server.files.size).toBe(3);
  });

  it("an_unknown_version_never_sends_an_empty_etag", async () => {
    const server = fresh("Beans in June\n\nWater daily");
    garden(server, "Beans in June\n\nWater twice daily", 2);
    let empty = 0;
    intercept(server, async (method, path, init, go) => {
      if (isPut(method, path) && !new Headers(init?.headers).get("if-match"))
        empty += 1;
      return go();
    });
    const request: Request = {
      base: { file: GARDEN, etag: "", text: "Beans in June\n\nWater daily" },
      parent: BOOK,
      name: "Garden.md",
      text: "Beans in July\n\nWater daily",
      join,
    };
    const saved = await save(server.api, request, texts);
    expect(empty).toBe(0);
    expect(saved.written?.base?.text).toBe(
      "Beans in July\n\nWater twice daily",
    );
    expectFile(server, "Beans in July\n\nWater twice daily", 3);
  });

  it("a_new_unreadable_copy_keeps_its_identity", async () => {
    const server = fresh("Beans in May\n\nWater daily");
    let creates = 0;
    intercept(server, async (method, path, _init, go) => {
      const response = await go();
      if (isNew(method, path) && creates++ < 2) {
        const name = creates === 1 ? "Garden (1).md" : "Garden (1) (1).md";
        const copy = [...server.files.values()].find(
          (one) => one.name === name,
        );
        if (copy) {
          copy.text =
            creates === 1
              ? "Beans in June THEIRS\n\nWater daily"
              : "Beans in August\n\nWater daily\n\nB THEIRS";
          copy.version += 1;
        }
      }
      return response;
    });
    const desk = newDesk(server);
    garden(server, "Beans in July\n\nWater daily", 2);
    const first = await desk.save(
      GARDEN,
      draft("Beans in June\n\nWater daily"),
    );
    const firstCopy = [...server.files.entries()].find(
      ([, one]) => one.name === "Garden (1).md",
    )?.[0];
    expect(first.written).toMatchObject({
      copy: firstCopy,
      name: "Garden (1).md",
    });
    expect(first.written?.base).toBeUndefined();
    const second = await desk.save(
      GARDEN,
      draft("Beans in August\n\nWater daily"),
    );
    const secondCopy = [...server.files.entries()].find(
      ([, one]) => one.name === "Garden (1) (1).md",
    )?.[0];
    expect(second.written).toMatchObject({
      copy: secondCopy,
      name: "Garden (1) (1).md",
    });
    expect(second.written?.base).toBeUndefined();
    const third = await desk.save(
      GARDEN,
      draft("Beans in September\n\nWater daily"),
    );
    expect(third.written).toMatchObject({
      copy: secondCopy,
      name: "Garden (1) (1).md",
      parent: BOOK,
      base: { text: "Beans in September\n\nWater daily\n\nB THEIRS" },
    });
    expect(at(server, firstCopy ?? "")).toMatchObject({
      text: "Beans in June THEIRS\n\nWater daily",
      version: 2,
    });
    expect(at(server, secondCopy ?? "")).toMatchObject({
      text: "Beans in September\n\nWater daily\n\nB THEIRS",
      version: 3,
    });
    expect(server.files.size).toBe(5);
  });

  it("a_later_conflict_keeps_its_new_copy", async () => {
    const server = fresh();
    const firstCopy = fileId(503);
    const secondCopy = fileId(504);
    let loseFirst = true;
    let loseCopy = true;
    intercept(server, async (method, path, _init, go) => {
      if (isPut(method, path)) {
        if (loseFirst) {
          loseFirst = false;
          lost();
        }
        if (loseCopy && path.includes(pathId(firstCopy))) {
          await go();
          loseCopy = false;
          lost();
        }
      }
      return go();
    });
    const desk = newDesk(server);
    expect(
      await desk.save(GARDEN, draft("First\n\nWater daily")),
    ).toMatchObject({
      unsure: true,
    });
    garden(server, "Theirs\n\nWater daily", 2);
    expect(
      await desk.save(GARDEN, draft("Second\n\nWater daily")),
    ).toMatchObject({
      unsure: true,
    });
    expect(at(server, firstCopy)).toMatchObject({
      text: "Second\n\nWater daily",
      version: 2,
    });
    server.files.set(firstCopy, {
      name: "Garden (1).md",
      parent: BOOK,
      text: "Changed again\n\nWater daily",
      version: 3,
    });
    const third = await desk.save(GARDEN, draft("Third\n\nWater daily"));
    expect(third.written).toMatchObject({
      copy: secondCopy,
      name: "Garden (1) (1).md",
      base: { file: secondCopy, etag: '"1"', text: "Third\n\nWater daily" },
    });
    expect(at(server, firstCopy)).toMatchObject({
      text: "Changed again\n\nWater daily",
      version: 3,
    });
    expect(at(server, secondCopy)).toMatchObject({
      text: "Third\n\nWater daily",
      version: 1,
    });
    expect(server.files.size).toBe(5);
  });
});

describe("Lost notes in the page", () => {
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
  const pass = (ms: number): Promise<unknown> =>
    vi.advanceTimersByTimeAsync(ms);
  const settle = async (): Promise<void> => {
    for (let i = 0; i < 50; i++) {
      await pass(500);
      await new Promise((resolve) => setImmediate(resolve));
    }
  };
  function opened(app: ReturnType<typeof openNotes>) {
    let done = false;
    const unmount = async (): Promise<void> => {
      if (done) return;
      done = true;
      await app.unmount();
    };
    cleanup.push(unmount);
    return { ...app, unmount };
  }
  async function page(server: NotesServer) {
    const app = opened(openNotes(server, notePath(GARDEN)));
    const area = await app.ui.findByRole("textbox", { name: "Text of Garden" });
    return { ...app, area };
  }
  async function newPage(server: NotesServer) {
    const app = opened(openNotes(server, "/"));
    await app.ui.findByRole("tree");
    fireEvent.click(app.ui.getByRole("button", { name: "New note" }));
    const area = await app.ui.findByRole("textbox", {
      name: "Text of the new note",
    });
    return { ...app, area };
  }
  const old = "Beans in May\n\nWater daily\n\nPeas";
  const theirs = old.replace("Peas", "Peas THEIRS");
  const june = "Beans in June\n\nWater daily\n\nPeas";
  const july = june.replace("June", "July");
  const ST = "Shopping\n\nMilk\n\nBread";
  const sMine = ST.replace("Milk", "Milk and eggs");
  const sTheir = ST.replace("Bread", "Bread THEIRS");
  const sWant = sMine.replace("Bread", "Bread THEIRS");
  const shopBox = (ui: ReturnType<typeof openNotes>["ui"]): HTMLElement => {
    const found = ui.queryAllByRole("textbox").find((el) => {
      try {
        return textOf(el).includes("Shopping");
      } catch {
        return false;
      }
    });
    if (!found) throw new Error("No Shopping editor");
    return found;
  };
  const shopFiles = (server: NotesServer) =>
    shopping(server).map(({ name, text }) => [name, text]);
  const typeOn = async (
    server: NotesServer,
    ui: ReturnType<typeof openNotes>["ui"],
  ) => {
    const box = shopBox(ui);
    const seen = textOf(box);
    write(box, seen.replace("eggs", "ten eggs"));
    await settle();
    expect({ seen, files: shopFiles(server) }).toEqual({
      seen: sWant,
      files: [["Shopping.md", sWant.replace("eggs", "ten eggs")]],
    });
  };
  function changeTheirLine(server: NotesServer): void {
    const file = [...server.files.values()].find(
      ({ name }) => name === "Shopping.md",
    );
    if (file) {
      file.text = sTheir;
      file.version += 1;
    }
  }

  it("a_replayed_join_is_shown_before_more_typing", async () => {
    const server = fresh(old);
    let n = 0;
    intercept(server, async (method, path, _init, go) => {
      const response = await go();
      if (isPut(method, path) && response.ok && n++ === 0) lost();
      return response;
    });
    const { area } = await page(server);
    garden(server, theirs, 2);
    write(area, june);
    await settle();
    const seen = textOf(area);
    write(area, seen.replace("June", "July"));
    await settle();
    expect(seen).toBe(june.replace("Peas", "Peas THEIRS"));
    expectFile(server, july.replace("Peas", "Peas THEIRS"), 4);
    expect(server.files.size).toBe(3);
  });

  it("leaving_a_new_note_while_it_joins_keeps_both_lines", async () => {
    const old = "Shopping\n\nMilk\n\nBread";
    const mine = old.replace("Milk", "Milk and eggs");
    const server = filled();
    let free = (): void => undefined;
    const gate = new Promise<void>((resolve) => {
      free = resolve;
    });
    let puts = 0;
    intercept(server, async (method, path, _init, go) => {
      if (isNew(method, path)) await gate;
      if (isPut(method, path) && puts++ === 0) {
        const file = [...server.files.values()].find(
          ({ name }) => name === "Shopping.md",
        );
        if (file) {
          file.text = old.replace("Bread", "Bread THEIRS");
          file.version += 1;
        }
      }
      return go();
    });
    const { area, unmount } = await newPage(server);
    write(area, old);
    await pass(PAUSE_MS + 200);
    write(area, mine);
    await unmount();
    free();
    await settle();
    expectShopping(server, mine.replace("Bread", "Bread THEIRS"), 3);
    expect(server.files.size).toBe(4);
  });

  it("leaving_a_new_note_without_a_version_reconciles", async () => {
    const old = "Shopping\n\nMilk\n\nBread";
    const mine = old.replace("Milk", "Milk and eggs");
    const server = filled();
    let free = (): void => undefined;
    const gate = new Promise<void>((resolve) => {
      free = resolve;
    });
    let creates = 0;
    intercept(server, async (method, path, _init, go) => {
      if (!isNew(method, path)) return go();
      const response = await go();
      if (creates++ === 0) {
        const file = [...server.files.values()].find(
          ({ name }) => name === "Shopping.md",
        );
        if (file) {
          file.text = old.replace("Bread", "Bread THEIRS");
          file.version += 1;
        }
        await gate;
      }
      return response;
    });
    const { area, unmount } = await newPage(server);
    write(area, old);
    await pass(PAUSE_MS + 200);
    write(area, mine);
    await unmount();
    free();
    await settle();
    expectShopping(server, mine.replace("Bread", "Bread THEIRS"), 3);
    expect(server.files.size).toBe(4);
  });

  it("staying_in_a_new_note_after_a_held_join", async () => {
    const server = filled();
    let free = (): void => undefined;
    const gate = new Promise<void>((resolve) => {
      free = resolve;
    });
    let creates = 0;
    intercept(server, async (method, path, _init, go) => {
      const response = await go();
      if (isNew(method, path) && creates++ === 0) {
        changeTheirLine(server);
        await gate;
      }
      return response;
    });
    const { area, ui } = await newPage(server);
    write(area, ST);
    await pass(PAUSE_MS + 200);
    write(area, sMine);
    free();
    await settle();
    await typeOn(server, ui);
    expect(server.files.size).toBe(4);
  });

  it("staying_in_a_new_note_after_a_lost_join", async () => {
    const server = filled();
    let creates = 0;
    intercept(server, async (method, path, _init, go) => {
      const response = await go();
      if (isNew(method, path) && creates++ === 0) lost();
      return response;
    });
    const { area, ui } = await newPage(server);
    write(area, ST);
    await pass(PAUSE_MS + 200);
    changeTheirLine(server);
    write(area, sMine);
    await settle();
    await settle();
    await typeOn(server, ui);
    expect(server.files.size).toBe(4);
  });

  it("typing_while_a_new_note_join_is_on_its_way", async () => {
    const server = filled();
    let free = (): void => undefined;
    const gate = new Promise<void>((resolve) => {
      free = resolve;
    });
    let join = (): void => undefined;
    const joined = new Promise<void>((resolve) => {
      join = resolve;
    });
    let creates = 0;
    let puts = 0;
    intercept(server, async (method, path, _init, go) => {
      const response = await go();
      if (isNew(method, path) && creates++ === 0) {
        changeTheirLine(server);
        await gate;
      }
      if (isPut(method, path) && puts++ === 0) await joined;
      return response;
    });
    const { area, ui } = await newPage(server);
    write(area, ST);
    await pass(PAUSE_MS + 200);
    write(area, sMine);
    free();
    for (let i = 0; i < 40 && puts === 0; i++) {
      await pass(500);
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    const box = shopBox(ui);
    write(box, sMine.replace("eggs", "ten eggs"));
    join();
    await settle();
    expect({ seen: textOf(box), files: shopFiles(server) }).toEqual({
      seen: sWant.replace("eggs", "ten eggs"),
      files: [["Shopping.md", sWant.replace("eggs", "ten eggs")]],
    });
    expect(server.files.size).toBe(4);
  });

  it("leaving_while_a_save_joins_keeps_both_lines", async () => {
    const server = fresh(old);
    let free = (): void => undefined;
    const gate = new Promise<void>((resolve) => {
      free = resolve;
    });
    let puts = 0;
    intercept(server, async (method, path, _init, go) => {
      if (!isPut(method, path)) return go();
      if (puts++ === 0) await gate;
      return go();
    });
    const { area, unmount } = await page(server);
    write(area, june);
    await pass(PAUSE_MS + 200);
    write(area, july);
    garden(server, theirs, 2);
    await unmount();
    free();
    await settle();
    expectFile(server, july.replace("Peas", "Peas THEIRS"), 4);
    expect(server.files.size).toBe(3);
  });

  async function newNoteOwnLine(
    leave: boolean,
    failUpload = false,
  ): Promise<void> {
    const server = filled();
    let freeCreate = (): void => undefined;
    const createGate = new Promise<void>((resolve) => {
      freeCreate = resolve;
    });
    let freeJoin = (): void => undefined;
    const joinGate = new Promise<void>((resolve) => {
      freeJoin = resolve;
    });
    let creates = 0;
    let puts = 0;
    let uploadFails = 0;
    let bad = 0;
    intercept(server, async (method, path, init, go) => {
      if (isPut(method, path) && !new Headers(init?.headers).get("if-match"))
        bad += 1;
      if (
        failUpload &&
        puts > 0 &&
        method === "POST" &&
        path.includes("/uploads") &&
        uploadFails++ === 0
      )
        lost();
      const response = await go();
      if (isNew(method, path) && creates++ === 0) {
        changeTheirLine(server);
        await createGate;
      }
      if (isPut(method, path) && puts++ === 0) await joinGate;
      return response;
    });
    const opened = await newPage(server);
    write(opened.area, ST);
    await pass(PAUSE_MS + 200);
    write(opened.area, sMine);
    freeCreate();
    for (let i = 0; i < 40 && puts === 0; i++) {
      await pass(500);
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    const box = shopBox(opened.ui);
    write(box, sMine.replace("Bread", "Bread MINE"));
    freeJoin();
    if (leave) {
      for (
        let i = 0;
        i < 80 &&
        !(
          shopBox(opened.ui).textContent.includes("MINE") &&
          !opened.ui.queryByText("Saving…")
        );
        i++
      ) {
        await pass(500);
        await new Promise((resolve) => setTimeout(resolve, 0));
      }
      await opened.unmount();
    }
    await settle();
    await settle();
    const all = shopFiles(server);
    expect({
      n: all.length,
      theirs: all.some(([, text]) => (text ?? "").includes("Bread THEIRS")),
      mine: all.some(([, text]) => (text ?? "").includes("Bread MINE")),
      bad,
    }).toEqual({ n: 2, theirs: true, mine: true, bad: 0 });
  }

  it.each([
    ["staying", false, false],
    ["staying_after_a_failed_try", false, true],
    ["leaving", true, false],
  ] as const)(
    "typing_on_their_line_while_a_new_note_join_is_on_its_way_%s_keeps_both",
    async (_name, leave, failUpload) => {
      await newNoteOwnLine(leave, failUpload);
    },
  );

  it("keeps_saving_in_a_copy_changed_before_its_version_is_read", async () => {
    const base = "Title\n\nOne\n\nTwo\n\nMiddle\n\nTail";
    const sent = base.replace("One", "One MINE");
    const copyEdit = sent.replace("Tail", "Tail THEIRS");
    const newer = sent.replace("Two", "Two MINE");
    const joined = newer.replace("Tail", "Tail THEIRS");
    const server = fresh(base);
    let free = (): void => undefined;
    const gate = new Promise<void>((resolve) => {
      free = resolve;
    });
    let creates = 0;
    let reached = (): void => undefined;
    const copied = new Promise<void>((resolve) => {
      reached = resolve;
    });
    intercept(server, async (method, path, _init, go) => {
      const response = await go();
      if (isNew(method, path) && creates++ === 0) {
        const copy = [...server.files.values()].find(
          ({ name }) => name === "Garden (1).md",
        );
        if (copy) {
          copy.text = copyEdit;
          copy.version = 2;
        }
        reached();
        await gate;
      }
      return response;
    });
    const { area, ui } = await page(server);
    garden(server, base.replace("One", "One THEIRS"), 2);
    write(area, sent);
    await pass(PAUSE_MS + 200);
    await copied;
    write(area, newer);
    free();
    await settle();
    expect(ui.queryByText("What you typed last is not saved yet.")).toBeNull();
    expect(textOf(area)).toBe(joined);
    expect(
      [...server.files.values()]
        .filter(({ name }) => name.startsWith("Garden"))
        .map(({ name, text }) => [name, text])
        .sort(),
    ).toEqual([
      ["Garden (1).md", joined],
      ["Garden.md", base.replace("One", "One THEIRS")],
    ]);
    expect(server.files.size).toBe(4);
  });

  it("clears_old_ticks_when_switching_to_a_changed_copy", async () => {
    const base = "- [ ] Milk\n\nOne\n\nTwo\n\nMiddle\n\nTail";
    const sent = base.replace("One", "One MINE");
    const copyEdit = sent.replace("Tail", "Tail THEIRS");
    const newer = sent.replace("Two", "Two MINE");
    const ticked = base.replace("[ ]", "[x]");
    const joined = ticked.replace("Tail", "Tail THEIRS");
    const server = fresh(base);
    let free = (): void => undefined;
    const gate = new Promise<void>((resolve) => {
      free = resolve;
    });
    let creates = 0;
    let reached = (): void => undefined;
    const copied = new Promise<void>((resolve) => {
      reached = resolve;
    });
    let emptyPut = 0;
    intercept(server, async (method, path, init, go) => {
      if (isPut(method, path) && !new Headers(init?.headers).get("if-match"))
        emptyPut += 1;
      const response = await go();
      if (isNew(method, path) && creates++ === 0) {
        const copy = [...server.files.values()].find(
          ({ name }) => name === "Garden (1).md",
        );
        if (copy) {
          copy.text = copyEdit;
          copy.version = 2;
        }
        reached();
        await gate;
      }
      return response;
    });
    const { area, ui } = await page(server);
    garden(server, base.replace("One", "One THEIRS"), 2);
    write(area, sent);
    await pass(PAUSE_MS + 200);
    await copied;
    write(area, newer);
    free();
    for (
      let i = 0;
      i < 100 && !ui.queryByText("Garden (1)", { selector: ".file" });
      i++
    ) {
      await pass(10);
      await Promise.resolve();
    }
    expect(ui.getByText("Garden (1)", { selector: ".file" })).toBeTruthy();
    write(area, base);
    fireEvent.click(ui.getByRole("checkbox", { name: /Milk/ }));
    await settle();
    expect(emptyPut).toBe(0);
    expect(at(server)).toMatchObject({
      text: base.replace("One", "One THEIRS"),
      version: 2,
    });
    expect(
      [...server.files.values()]
        .filter(({ name }) => name.startsWith("Garden ("))
        .map(({ name, text }) => [name, text]),
    ).toEqual([["Garden (1).md", joined]]);
    expect(textOf(area)).toBe(joined);
    expect(server.files.size).toBe(4);
  });

  async function lostNewNoteAndSwitch(their: string): Promise<NotesServer> {
    const server = filled();
    let creates = 0;
    intercept(server, async (method, path, _init, go) => {
      const response = await go();
      if (isNew(method, path) && creates++ === 0) {
        const file = [...server.files.values()].find(
          ({ name }) => name === "Shopping.md",
        );
        if (file) {
          file.text = their;
          file.version = 2;
        }
        lost();
      }
      return response;
    });
    const { area, ui } = await newPage(server);
    write(area, ST);
    await pass(PAUSE_MS + 200);
    for (
      let i = 0;
      i < 20 && !ui.queryAllByText("Not saved: no connection").length;
      i++
    )
      await pass(10);
    expect(creates).toBe(1);
    write(area, sMine);
    fireEvent.click(ui.getByRole("treeitem", { name: "Garden" }));
    await settle();
    return server;
  }

  it("switching_away_after_a_lost_reply_joins_newer_text", async () => {
    const server = await lostNewNoteAndSwitch(sTheir);
    expectShopping(server, sWant, 3);
    expect(server.files.size).toBe(4);
  });

  it("switching_away_after_a_lost_reply_keeps_both_on_conflict", async () => {
    const server = await lostNewNoteAndSwitch(ST.replace("Milk", "Oat"));
    expect(
      [...server.files.values()]
        .filter(({ name }) => name.startsWith("Shopping"))
        .map(({ name, text, version }) => [name, text, version])
        .sort(),
    ).toEqual([
      ["Shopping (1).md", sMine, 1],
      ["Shopping.md", ST.replace("Milk", "Oat"), 2],
    ]);
    expect(server.files.size).toBe(5);
  });

  it("typing_on_their_line_while_an_existing_join_is_on_its_way_keeps_both", async () => {
    const base = "Beans in May\n\nWater daily\n\nPeas";
    const server = fresh(base);
    let free = (): void => undefined;
    const gate = new Promise<void>((resolve) => {
      free = resolve;
    });
    let puts = 0;
    let bad = 0;
    intercept(server, async (method, path, init, go) => {
      if (isPut(method, path) && !new Headers(init?.headers).get("if-match"))
        bad += 1;
      const response = await go();
      if (isPut(method, path) && puts++ === 1) await gate;
      return response;
    });
    const { area } = await page(server);
    garden(server, base.replace("Peas", "Peas THEIRS"), 2);
    write(area, base.replace("May", "June"));
    await pass(PAUSE_MS + 200);
    for (let i = 0; i < 40 && puts < 2; i++) {
      await pass(500);
      await new Promise((resolve) => setTimeout(resolve, 0));
    }
    write(area, base.replace("May", "June").replace("Peas", "Peas MINE"));
    free();
    await settle();
    await settle();
    expect(bad).toBe(0);
    expect(
      [...server.files.values()]
        .filter(({ name }) => name.startsWith("Garden"))
        .map(({ name, text }) => [name, text])
        .sort(),
    ).toEqual([
      ["Garden (1).md", "Beans in June\n\nWater daily\n\nPeas MINE"],
      ["Garden.md", "Beans in June\n\nWater daily\n\nPeas THEIRS"],
    ]);
    expect(server.files.size).toBe(4);
  });

  const tickBase = "- [ ] Milk\n\nOne\n\nTwo\n\nMiddle\n\nTail";
  const tickFirst = tickBase.replace("One", "One MINE");
  const tickOrig = tickBase.replace("One", "One THEIRS");
  const ticked = (text: string): string => text.replace("[ ]", "[x]");
  const milk = (ui: ReturnType<typeof openNotes>["ui"]): HTMLElement =>
    ui.getByRole("checkbox", { name: /Milk/ });
  const tickFiles = (server: NotesServer) =>
    [...server.files.values()]
      .filter(({ name }) => name.startsWith("Garden"))
      .map(({ name, text }) => [name, text])
      .sort();
  async function tickClash(edited: boolean) {
    const server = fresh(tickBase);
    let free = (): void => undefined;
    const gate = new Promise<void>((resolve) => {
      free = resolve;
    });
    let reached = (): void => undefined;
    const copied = new Promise<void>((resolve) => {
      reached = resolve;
    });
    let creates = 0;
    intercept(server, async (method, path, _init, go) => {
      const response = await go();
      if (isNew(method, path) && creates++ === 0) {
        if (edited) {
          const copy = [...server.files.values()].find(
            ({ name }) => name === "Garden (1).md",
          );
          if (copy) {
            copy.text = tickFirst.replace("Tail", "Tail THEIRS");
            copy.version = 2;
          }
        }
        reached();
        await gate;
      }
      return response;
    });
    const app = await page(server);
    garden(server, tickOrig, 2);
    write(app.area, tickFirst);
    await pass(PAUSE_MS + 200);
    await copied;
    return { ...app, server, free };
  }
  const versions = [
    ["unknown", true],
    ["known", false],
  ] as const;
  const until = async (done: () => boolean): Promise<boolean> => {
    for (let i = 0; i < 60 && !done(); i++) {
      await pass(1000);
      await Promise.resolve();
    }
    return done();
  };
  const expectCopy = (
    server: NotesServer,
    expected: string,
    more: {
      readonly page?: string | undefined;
      readonly shut?: boolean | undefined;
    } = {},
  ): void => {
    expect({
      ...("page" in more && { page: more.page }),
      ...("shut" in more && { shut: more.shut }),
      orig: at(server)?.text,
      files: tickFiles(server),
    }).toEqual({
      ...("page" in more && { page: expected }),
      ...("shut" in more && { shut: true }),
      orig: tickOrig,
      files: [
        ["Garden (1).md", expected],
        ["Garden.md", tickOrig],
      ],
    });
  };
  const theirTick = (edited: boolean): string =>
    ticked(edited ? tickBase.replace("Tail", "Tail THEIRS") : tickBase);

  const tickKinds = [
    ["keeps_a_pending_tick_when_a_conflict_copy_arrives", "arrives"],
    ["keeps_typing_after_a_pending_tick_moves_to_a_copy", "typing"],
    ["keeps_a_pending_tick_when_closing_into_a_copy", "closing"],
  ] as const;
  it.each(
    tickKinds.flatMap(([name, kind]) =>
      versions.map(
        ([version, edited]) => [name, version, kind, edited] as const,
      ),
    ),
  )("%s_%s", async (_name, _version, kind, edited) => {
    const { area, ui, server, free, close } = await tickClash(edited);
    write(area, tickBase);
    fireEvent.click(milk(ui));
    let shut: boolean | undefined;
    let closing: Promise<void> | undefined;
    if (kind === "closing") {
      closing = close().then((yes) => {
        shut = yes;
      });
      free();
      await until(() => shut !== undefined);
      await closing;
      await settle();
    } else {
      free();
      if (kind === "typing") {
        await pass(1500);
        await settle();
        write(area, textOf(area).replace("Middle", "Middle LATER"));
      }
      await settle();
    }
    const expected =
      kind === "typing"
        ? theirTick(edited).replace("Middle", "Middle LATER")
        : theirTick(edited);
    expectCopy(
      server,
      expected,
      kind === "closing" ? { shut } : { page: textOf(area) },
    );
  });

  it("keeps_a_tick_made_during_an_ordinary_save_when_text_returns", async () => {
    const server = fresh(tickBase);
    let free = (): void => undefined;
    const gate = new Promise<void>((resolve) => {
      free = resolve;
    });
    let puts = 0;
    intercept(server, async (method, path, _init, go) => {
      const response = await go();
      if (isPut(method, path) && puts++ === 0) await gate;
      return response;
    });
    const { area, ui } = await page(server);
    write(area, tickFirst);
    await pass(PAUSE_MS + 200);
    write(area, tickBase);
    fireEvent.click(milk(ui));
    free();
    await settle();
    expect({ page: textOf(area), files: tickFiles(server) }).toEqual({
      page: ticked(tickBase),
      files: [["Garden.md", ticked(tickBase)]],
    });
  });

  it("keeps_a_tick_made_while_a_newer_version_loads_close", async () => {
    const server = fresh(tickBase);
    let gate: Promise<void> | undefined;
    let free = (): void => undefined;
    let reading = 0;
    intercept(server, async (method, path, _init, go) => {
      const response = await go();
      if (gate && method === "GET" && path.endsWith("/content")) {
        reading += 1;
        await gate;
      }
      return response;
    });
    const { ui, close } = await page(server);
    await pass(1000);
    gate = new Promise<void>((resolve) => {
      free = resolve;
    });
    garden(server, tickBase.replace("Tail", "Tail THEIRS"), 2);
    expect(await until(() => reading > 0)).toBe(true);
    fireEvent.click(milk(ui));
    free();
    gate = undefined;
    await pass(100);
    let shut: boolean | undefined;
    const closing = close().then((yes) => {
      shut = yes;
    });
    expect(await until(() => shut !== undefined)).toBe(true);
    await closing;
    const text = ticked(tickBase.replace("Tail", "Tail THEIRS"));
    expect({ shut, text: at(server)?.text, files: tickFiles(server) }).toEqual({
      shut: true,
      text,
      files: [["Garden.md", text]],
    });
  });

  it("shows_newer_version_after_tick_and_untick_during_load", async () => {
    const server = fresh(tickBase);
    let gate: Promise<void> | undefined;
    let free = (): void => undefined;
    let reading = 0;
    let reads = 0;
    intercept(server, async (method, path, _init, go) => {
      if (method === "GET" && path.endsWith("/content")) reads += 1;
      const response = await go();
      if (gate && method === "GET" && path.endsWith("/content")) {
        reading += 1;
        await gate;
      }
      return response;
    });
    const { ui } = await page(server);
    await pass(1000);
    gate = new Promise<void>((resolve) => {
      free = resolve;
    });
    garden(server, tickBase.replace("Tail", "Tail THEIRS"), 2);
    expect(await until(() => reading > 0)).toBe(true);
    fireEvent.click(milk(ui));
    fireEvent.click(milk(ui));
    free();
    gate = undefined;
    await pass(3000);
    await settle();
    const text = tickBase.replace("Tail", "Tail THEIRS");
    expect(textOf(ui.getByRole("textbox"))).toBe(text);
    const settled = reads;
    await pass(60_000);
    await settle();
    expect({ page: textOf(ui.getByRole("textbox")), reads }).toEqual({
      page: text,
      reads: settled,
    });
  });
});

describe("Releasing a taken-back draft", () => {
  it("release_keeps_a_draft_while_its_save_runs", async () => {
    const server = fresh();
    let reject: (() => void) | undefined;
    let started = (): void => undefined;
    const reached = new Promise<void>((resolve) => {
      started = resolve;
    });
    intercept(server, async (method, path, _init, go) => {
      if (isPut(method, path) && reject === undefined)
        return new Promise<Response>((_, no) => {
          reject = () => {
            no(new TypeError("Failed to fetch"));
          };
          started();
        });
      return go();
    });
    const desk = newDesk(server);
    const saving = desk.save(GARDEN, draft(JUNE));
    await reached;
    desk.release(GARDEN);
    reject?.();
    await saving;
    expect(await desk.left(GARDEN)).toMatchObject({ text: JUNE });
  });

  it("release_keeps_a_draft_after_a_lost_answer", async () => {
    const server = fresh();
    let lose = true;
    intercept(server, async (method, path, _init, go) => {
      if (lose && isPut(method, path)) {
        lose = false;
        lost();
      }
      return go();
    });
    const desk = newDesk(server);
    expect(await desk.save(GARDEN, draft(JUNE))).toMatchObject({
      unsure: true,
    });
    desk.release(GARDEN);
    expect(await desk.left(GARDEN)).toMatchObject({ text: JUNE });
  });

  it("release_keeps_a_draft_when_a_saved_version_is_unknown", async () => {
    const server = fresh();
    server.etags = false;
    const desk = newDesk(server);
    expect(
      (await desk.save(GARDEN, draft(JUNE))).written?.base,
    ).toBeUndefined();
    desk.hold(GARDEN, draft(JULY));
    desk.release(GARDEN);
    expect(await desk.left(GARDEN)).toMatchObject({ text: JULY });
  });

  it("release_keeps_a_draft_when_a_copy_version_is_unknown", async () => {
    const server = fresh();
    intercept(server, async (method, path, _init, go) => {
      const response = await go();
      if (isNew(method, path)) {
        const copy = [...server.files.values()].find(
          (one) => one.name === "Garden (1).md",
        );
        if (copy) {
          copy.text = "THEIRS\n\nWater daily";
          copy.version += 1;
        }
      }
      return response;
    });
    const desk = newDesk(server);
    garden(server, JUNE, 2);
    const saved = await desk.save(GARDEN, draft(JULY));
    expect(saved.written).toMatchObject({ name: "Garden (1).md" });
    expect(saved.written?.base).toBeUndefined();
    desk.hold(GARDEN, draft(JULY));
    desk.release(GARDEN);
    expect(await desk.left(GARDEN)).toMatchObject({ text: JULY });
  });

  it("release_forgets_a_new_files_known_version_draft", async () => {
    const server = filled();
    const desk = newDesk(server);
    const saved = await desk.save("n", note(SHOP));
    expect(saved.written?.copy).toBeDefined();
    expect(saved.written?.base?.text).toBe(SHOP);
    desk.hold("n", note(SHOP_MINE));
    desk.release("n");
    expect(await desk.left("n")).toBeUndefined();
    const later = await desk.save("n", note(SHOP_MINE));
    expect(later.written?.copy).toBe(saved.written?.copy);
    expectShopping(server, SHOP_MINE, 2);
  });
});

describe("Unsettled plain saves", () => {
  it("unsettled_reports_running_and_settled_text", async () => {
    const server = fresh();
    let release = (): void => undefined;
    let reached = (): void => undefined;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const started = new Promise<void>((resolve) => {
      reached = resolve;
    });
    let held = false;
    intercept(server, async (method, path, _init, go) => {
      if (isPut(method, path) && !held) {
        held = true;
        reached();
        await gate;
      }
      return go();
    });
    const desk = newDesk(server);
    expect(desk.unsettled(GARDEN, MAY)).toBe(false);
    const saving = desk.save(GARDEN, draft(JUNE));
    await started;
    expect(desk.unsettled(GARDEN, JUNE)).toBe(false);
    expect(desk.unsettled(GARDEN, MAY)).toBe(true);
    release();
    await saving;
    expect(desk.unsettled(GARDEN, MAY)).toBe(false);
    expect(desk.unsettled(GARDEN, JUNE)).toBe(false);
  });

  it("unsettled_reports_a_lost_save", async () => {
    const server = fresh();
    losePut(server);
    const desk = newDesk(server);
    expect(desk.unsettled(GARDEN, MAY)).toBe(false);
    expect(await desk.save(GARDEN, draft(JUNE))).toMatchObject({
      unsure: true,
    });
    expect(desk.unsettled(GARDEN, JUNE)).toBe(true);
    expect(desk.unsettled(GARDEN, MAY)).toBe(true);
  });

  it("undo_replay_after_a_lost_save_412_makes_no_copy", async () => {
    const server = fresh();
    let lose = true;
    intercept(server, async (method, path, _init, go) => {
      if (lose && isPut(method, path)) {
        lose = false;
        lost();
      }
      return go();
    });
    const desk = newDesk(server);
    expect(await desk.save(GARDEN, draft(JUNE))).toMatchObject({
      unsure: true,
    });
    const theirs = JUNE.replace("June", "June THEIRS");
    garden(server, theirs, 2);
    const undone = await desk.save(GARDEN, draft(MAY));
    expect(undone.unsure).toBeUndefined();
    expect(undone.written).toBeUndefined();
    expect(server.files.size).toBe(3);
    expect(at(server)).toMatchObject({ text: theirs, version: 2 });
    expect(server.writes.filter(({ method }) => method === "POST")).toEqual([]);
    expect(
      server.writes
        .filter(({ method, path }) => isPut(method, path))
        .map(({ text }) => text),
    ).toEqual([JUNE]);
    expect(await desk.left(GARDEN)).toBeUndefined();
  });

  it("save_all_replays_lost_save_then_saves_undo", async () => {
    const server = fresh();
    losePut(server);
    const desk = newDesk(server);
    expect(await desk.save(GARDEN, draft(JUNE))).toMatchObject({
      unsure: true,
    });
    desk.typed(GARDEN, draft(MAY));
    desk.release(GARDEN, { file: GARDEN, etag: '"1"', text: MAY });
    expect(await desk.saveAll()).toBe(true);
    expect(await desk.left(GARDEN)).toBeUndefined();
    expect(desk.waiting).toBe(false);
    expectFile(server, MAY, 3);
    expect(server.files.size).toBe(3);
    const puts = server.writes.filter(({ method, path }) =>
      isPut(method, path),
    );
    expect(puts.map(({ text, replay }) => [text, replay])).toEqual([
      [JUNE, false],
      [JUNE, true],
      [MAY, false],
    ]);
    expect(puts[0]?.key).toBe(puts[1]?.key);
    expect(puts[2]?.key).not.toBe(puts[1]?.key);
  });

  it("save_all_keeps_undo_after_an_unanswered_undo", async () => {
    const server = fresh();
    let puts = 0;
    let dropped: string | null = null;
    intercept(server, async (method, path, init, go) => {
      if (!isPut(method, path)) return go();
      puts += 1;
      if (puts === 1) {
        await go();
        lost();
      }
      if (puts === 3) {
        dropped = new Headers(init?.headers).get("idempotency-key");
        lost();
      }
      return go();
    });
    const desk = newDesk(server);
    expect(await desk.save(GARDEN, draft(JUNE))).toMatchObject({
      unsure: true,
    });
    desk.typed(GARDEN, draft(MAY));
    desk.release(GARDEN, { file: GARDEN, etag: '"1"', text: MAY });
    expect(await desk.saveAll()).toBe(false);
    expect(puts).toBe(3);
    expect(desk.waiting).toBe(true);
    expect(await desk.left(GARDEN)).toMatchObject({ text: MAY });
    expectFile(server, JUNE, 2);
    expect(
      server.writes
        .filter(({ method, path }) => isPut(method, path))
        .map(({ text, replay }) => [text, replay]),
    ).toEqual([
      [JUNE, false],
      [JUNE, true],
    ]);
    expect(await desk.saveAll()).toBe(true);
    expect(puts).toBe(4);
    expect(desk.waiting).toBe(false);
    expect(await desk.left(GARDEN)).toBeUndefined();
    expectFile(server, MAY, 3);
    expect(server.files.size).toBe(3);
    const after = server.writes.filter(({ method, path }) =>
      isPut(method, path),
    );
    expect(after.map(({ text, replay }) => [text, replay])).toEqual([
      [JUNE, false],
      [JUNE, true],
      [MAY, false],
    ]);
    expect(after[2]?.key).toBe(dropped);
    expect(after[2]?.key).not.toBe(after[1]?.key);
  });

  it.each([403, 404] as const)(
    "save_all_keeps_undo_after_a_refused_%i_undo",
    async (status) => {
      const server = fresh();
      let puts = 0;
      intercept(server, async (method, path, _init, go) => {
        if (!isPut(method, path)) return go();
        puts += 1;
        if (puts === 1) {
          await go();
          lost();
        }
        if (puts === 3)
          return problem(
            status,
            status === 403
              ? "urn:stube:problem:forbidden"
              : "urn:stube:problem:not-found",
            "Refused",
          );
        return go();
      });
      const desk = newDesk(server);
      expect(await desk.save(GARDEN, draft(JUNE))).toMatchObject({
        unsure: true,
      });
      desk.typed(GARDEN, draft(MAY));
      desk.release(GARDEN, { file: GARDEN, etag: '"1"', text: MAY });
      expect(await desk.saveAll()).toBe(false);
      expect(puts).toBe(3);
      expect(desk.waiting).toBe(true);
      expect(await desk.left(GARDEN)).toMatchObject({ text: MAY });
      expectFile(server, JUNE, 2);
      expect(
        server.writes
          .filter(({ method, path }) => isPut(method, path))
          .map(({ text, replay }) => [text, replay]),
      ).toEqual([
        [JUNE, false],
        [JUNE, true],
      ]);
    },
  );
});
