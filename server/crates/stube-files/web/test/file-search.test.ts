import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Space } from "../src/api.ts";
import {
  FileSearch,
  type SearchState,
  locationOf,
  parseSearchRoute,
  searchPath,
} from "../src/search.ts";
import {
  FAMILY,
  HOME,
  SEARCH,
  SPACES,
  fileId,
  filesContext,
  folderId,
  node,
  page,
  pathPath,
  problem,
  searchKey,
  searchHit as hit,
} from "./fixtures.ts";
import { files } from "../src/texts/files-en.ts";
import { frame } from "../src/texts/frame-en.ts";

const HOME_SPACE: Space = {
  id: "sp_home",
  kind: "home",
  name: null,
  root: HOME,
  state: "s1",
};
const FAMILY_SPACE: Space = {
  id: "sp_family",
  kind: "shared",
  name: "Family",
  root: FAMILY,
  state: "s1",
};
const SPACE_LIST = [HOME_SPACE, FAMILY_SPACE];

const CONTRACT = hit(fileId(10), "Mietvertrag.txt");
const DOCS = node(folderId(3), "Docs");
const ROOT = node(HOME, "");

/** A promise settled from the test, to answer a request late. */
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

/** What a search reports: every state it emitted. */
function harness(api: Record<string, unknown>, delay?: number) {
  const ctx = filesContext({ api: { ...SPACES, ...api } });
  const states: SearchState[] = [];
  const stop = new AbortController();
  const search = new FileSearch({
    api: ctx.api,
    signal: stop.signal,
    spaces: () => SPACE_LIST,
    names: files.places,
    unread: frame.unread,
    onChange: (state) => states.push(state),
    ...(delay === undefined ? {} : { delay }),
  });
  const requests = (): string[] =>
    ctx.calls.api.filter((key) => key.includes(SEARCH));
  return { ctx, search, states, requests, stop };
}
const settle = async (ms: number): Promise<void> => {
  await vi.advanceTimersByTimeAsync(ms);
};

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("Files search while typing", () => {
  it("sends_nothing_below_two_characters_and_says_so", async () => {
    const { search, requests } = harness({});
    search.query("", null);
    expect(search.state.phase).toBe("idle");
    search.query("m", null);
    expect(search.state.phase).toBe("short");
    search.query(" m ", null);
    expect(search.state.phase).toBe("short");
    await settle(1000);
    expect(requests()).toEqual([]);
  });

  it("waits_200ms_after_the_last_keystroke_and_sends_one_request", async () => {
    const { search, requests } = harness({
      [searchKey({ q: "mietv" })]: page([CONTRACT]),
    });
    for (const text of ["mi", "mie", "miet", "mietv"]) {
      search.query(text, null);
      await settle(100);
    }
    expect(requests()).toEqual([]);
    await settle(100);
    expect(requests()).toEqual([searchKey({ q: "mietv" })]);
    expect(search.state).toMatchObject({ phase: "done", text: "mietv" });
    expect(search.state.rows.map((row) => row.name)).toEqual([
      "Mietvertrag.txt",
    ]);
  });

  it("drops_an_answer_that_arrives_after_a_newer_query", async () => {
    const first = deferred<Response>();
    const { search, states } = harness({
      [searchKey({ q: "miet" })]: () => first.promise,
      [searchKey({ q: "mietv" })]: page([CONTRACT]),
    });
    search.query("miet", null);
    await settle(200);
    search.query("mietv", null);
    await settle(200);
    expect(search.state).toMatchObject({ phase: "done", text: "mietv" });
    first.resolve(Response.json(page([hit(fileId(11), "Miete.pdf")])));
    await settle(50);
    expect(search.state.rows.map((row) => row.name)).toEqual([
      "Mietvertrag.txt",
    ]);
    expect(
      states.some((state) => state.rows.some((r) => r.name === "Miete.pdf")),
    ).toBe(false);
  });

  it("aborts_the_request_of_a_query_that_is_replaced", async () => {
    let aborted = false;
    const { search } = harness({
      [searchKey({ q: "miet" })]: (request: Request) =>
        new Promise<Response>((_, reject) => {
          request.signal.addEventListener("abort", () => {
            aborted = true;
            reject(new DOMException("aborted", "AbortError"));
          });
        }),
    });
    search.query("miet", null);
    await settle(200);
    search.query("m", null);
    await settle(0);
    expect(aborted).toBe(true);
    expect(search.state.phase).toBe("short");
  });

  it("limits_the_search_to_a_folder_only_when_asked", async () => {
    const { search, requests } = harness({
      [searchKey({ q: "tax", folder: DOCS.id })]: page([]),
      [searchKey({ q: "tax" })]: page([]),
    });
    search.query("tax", DOCS.id);
    await settle(200);
    search.query("tax", null);
    await settle(200);
    expect(requests()).toEqual([
      searchKey({ q: "tax", folder: DOCS.id }),
      searchKey({ q: "tax" }),
    ]);
  });

  it("the_same_query_again_sends_nothing", async () => {
    const { search, requests } = harness({
      [searchKey({ q: "tax" })]: page([]),
    });
    search.query("tax", null);
    await settle(200);
    search.query("tax", null);
    await settle(400);
    expect(requests()).toHaveLength(1);
  });

  it("stops_everything_when_the_window_closes", async () => {
    const { search, requests, stop } = harness({
      [searchKey({ q: "tax" })]: page([]),
    });
    search.query("tax", null);
    stop.abort();
    await settle(500);
    expect(requests()).toEqual([]);
  });
});

describe("Files search results", () => {
  it("an_empty_answer_is_a_result_and_two_letters_get_a_hint", async () => {
    const { search } = harness({
      [searchKey({ q: "xy" })]: page([]),
      [searchKey({ q: "xyz" })]: page([]),
    });
    search.query("xy", null);
    await settle(200);
    expect(search.state).toMatchObject({
      phase: "done",
      rows: [],
      tryWholeWord: true,
    });
    search.query("xyz", null);
    await settle(200);
    expect(search.state).toMatchObject({
      phase: "done",
      rows: [],
      tryWholeWord: false,
    });
  });

  it("shows_the_text_found_only_where_the_name_does_not_contain_the_words", async () => {
    const { search } = harness({
      [searchKey({ q: "Kaution Miete" })]: page([
        hit(fileId(10), "Kaution Miete.txt", "<b>Kaution</b> und <b>Miete</b>"),
        hit(
          fileId(11),
          "Entwurf.txt",
          "…die <b>Kaution</b> beträgt <script>alert(1)</script> zwei <b>Miete</b>n …",
        ),
        hit(fileId(12), "Notiz.txt", ""),
      ]),
    });
    search.query("Kaution Miete", null);
    await settle(200);
    expect(search.state.rows.map((row) => row.text)).toEqual([
      "",
      "…die Kaution beträgt <script>alert(1)</script> zwei Mieten …",
      "",
    ]);
  });

  it("keeps_folders_and_files_and_their_media_type", async () => {
    const { search } = harness({
      [searchKey({ q: "docs" })]: page([
        hit(folderId(3), "Docs"),
        hit(fileId(4), "docs.md"),
      ]),
    });
    search.query("docs", null);
    await settle(200);
    expect(
      search.state.rows.map(({ id, kind, mime }) => ({ id, kind, mime })),
    ).toEqual([
      { id: folderId(3), kind: "folder", mime: null },
      { id: fileId(4), kind: "file", mime: "text/plain" },
    ]);
  });

  it("a_failed_search_is_a_problem_and_a_retry_runs_it_again", async () => {
    let calls = 0;
    const { search } = harness({
      [searchKey({ q: "tax" })]: () => {
        calls += 1;
        return calls === 1
          ? problem(503, "urn:stube:problem:unavailable", "Search is busy")
          : Response.json(page([CONTRACT]));
      },
    });
    search.query("tax", null);
    await settle(200);
    expect(search.state.phase).toBe("failed");
    expect(search.state.problem?.title).toBe("Search is busy");
    search.retry();
    await settle(0);
    expect(search.state).toMatchObject({ phase: "done" });
    expect(search.state.rows).toHaveLength(1);
  });

  it("a_lost_connection_is_a_problem_too", async () => {
    const { search } = harness({
      [searchKey({ q: "tax" })]: () => {
        throw new TypeError("network down");
      },
    });
    search.query("tax", null);
    await settle(200);
    expect(search.state.phase).toBe("failed");
    expect(search.state.problem?.title).toBeTruthy();
  });

  it("more_appends_the_next_page_by_its_cursor", async () => {
    const { search, requests } = harness({
      [searchKey({ q: "txt" })]: page([CONTRACT], "c2"),
      [searchKey({ q: "txt", cursor: "c2" })]: page([hit(fileId(11), "b.txt")]),
    });
    search.query("txt", null);
    await settle(200);
    expect(search.state.more).toBe(true);
    search.more();
    search.more();
    await settle(0);
    expect(search.state.more).toBe(false);
    expect(search.state.rows.map((row) => row.name)).toEqual([
      "Mietvertrag.txt",
      "b.txt",
    ]);
    expect(requests()).toHaveLength(2);
  });

  it("a_failed_next_page_keeps_the_rows_and_can_be_retried", async () => {
    let calls = 0;
    const { search } = harness({
      [searchKey({ q: "txt" })]: page([CONTRACT], "c2"),
      [searchKey({ q: "txt", cursor: "c2" })]: () => {
        calls += 1;
        return calls === 1
          ? problem(503, "urn:stube:problem:unavailable")
          : Response.json(page([hit(fileId(11), "b.txt")]));
      },
    });
    search.query("txt", null);
    await settle(200);
    search.more();
    await settle(0);
    expect(search.state).toMatchObject({ phase: "done", moreFailed: true });
    expect(search.state.rows).toHaveLength(1);
    search.more();
    await settle(0);
    expect(search.state).toMatchObject({ phase: "done", moreFailed: false });
    expect(search.state.rows).toHaveLength(2);
  });

  it("writes_nothing_to_the_console", async () => {
    const spies = (["log", "info", "warn", "error", "debug"] as const).map(
      (method) => vi.spyOn(console, method).mockImplementation(() => undefined),
    );
    const { search } = harness({
      [searchKey({ q: "secret" })]: problem(500, "about:blank"),
    });
    search.query("secret", null);
    await settle(200);
    expect(search.state.phase).toBe("failed");
    for (const spy of spies) expect(spy).not.toHaveBeenCalled();
  });
});

describe("Files search locations", () => {
  const inDocs = hit(fileId(10), "tax.pdf");
  const inRoot = hit(fileId(11), "tax.md");

  it("rows_appear_at_once_and_the_location_fills_in", async () => {
    const path = deferred<Response>();
    const { search } = harness({
      [searchKey({ q: "tax" })]: page([inDocs]),
      [pathPath(inDocs.id)]: () => path.promise,
    });
    search.query("tax", null);
    await settle(200);
    expect(search.state.rows[0]).toMatchObject({
      name: "tax.pdf",
      location: null,
    });
    path.resolve(Response.json({ items: [ROOT, DOCS] }));
    await settle(0);
    expect(search.state.rows[0]?.location).toBe("Home / Docs");
  });

  it("a_failed_location_never_hides_the_row", async () => {
    const { search } = harness({
      [searchKey({ q: "tax" })]: page([inDocs, inRoot]),
      [pathPath(inDocs.id)]: problem(404, "urn:stube:problem:not-found"),
      [pathPath(inRoot.id)]: { items: [ROOT] },
    });
    search.query("tax", null);
    await settle(200);
    expect(search.state.rows.map((row) => [row.name, row.location])).toEqual([
      ["tax.pdf", null],
      ["tax.md", "Home"],
    ]);
  });

  it("asks_for_four_locations_at_a_time", async () => {
    const hits = Array.from({ length: 10 }, (_, i) =>
      hit(fileId(20 + i), `t${String(i)}.txt`),
    );
    const gates = hits.map(() => deferred<Response>());
    let open = 0;
    let most = 0;
    const api: Record<string, unknown> = {
      [searchKey({ q: "txt" })]: page(hits),
    };
    hits.forEach((h, i) => {
      api[pathPath(h.id)] = async () => {
        open += 1;
        most = Math.max(most, open);
        const answer = await gates[i]?.promise;
        open -= 1;
        return answer;
      };
    });
    const { search } = harness(api);
    search.query("txt", null);
    await settle(200);
    expect(open).toBe(4);
    for (const gate of gates) {
      gate.resolve(Response.json({ items: [ROOT] }));
      await settle(0);
    }
    expect(most).toBe(4);
    expect(search.state.rows.every((row) => row.location === "Home")).toBe(
      true,
    );
  });

  it("asks_for_a_location_once_per_object", async () => {
    const { search, ctx } = harness({
      [searchKey({ q: "tax" })]: page([inDocs]),
      [searchKey({ q: "taxe" })]: page([inDocs]),
      [pathPath(inDocs.id)]: { items: [ROOT, DOCS] },
    });
    search.query("tax", null);
    await settle(200);
    search.query("taxe", null);
    await settle(200);
    expect(
      ctx.calls.api.filter((key) => key === pathPath(inDocs.id)),
    ).toHaveLength(1);
    expect(search.state.rows[0]?.location).toBe("Home / Docs");
  });

  it("a_new_query_stops_the_location_requests_of_the_old_one", async () => {
    let seen = 0;
    const { search } = harness({
      [searchKey({ q: "tax" })]: page([inDocs]),
      [searchKey({ q: "x" })]: page([]),
      [pathPath(inDocs.id)]: (request: Request) =>
        new Promise<Response>((_, reject) => {
          seen += 1;
          request.signal.addEventListener("abort", () => {
            reject(new DOMException("aborted", "AbortError"));
          });
        }),
    });
    search.query("tax", null);
    await settle(200);
    expect(seen).toBe(1);
    search.query("t", null);
    await settle(0);
    expect(search.state.phase).toBe("short");
  });
});

describe("locationOf", () => {
  it("names_the_space_and_the_folders_below_it", () => {
    expect(locationOf([ROOT, DOCS], SPACE_LIST, files.places)).toBe(
      "Home / Docs",
    );
    expect(locationOf([ROOT], SPACE_LIST, files.places)).toBe("Home");
    expect(locationOf([node(FAMILY, ""), DOCS], SPACE_LIST, files.places)).toBe(
      "Family / Docs",
    );
  });

  it("starts_at_shared_with_me_when_the_upper_folders_are_not_visible", () => {
    // The path starts at the highest folder the caller may view, not at a space root.
    expect(
      locationOf([DOCS, node(folderId(4), "2026")], SPACE_LIST, files.places),
    ).toBe("Shared with me / … / Docs / 2026");
    expect(locationOf([], SPACE_LIST, files.places)).toBe("Shared with me");
  });

  it("names_whose_whole_space_it_is", () => {
    const theirs = (owner?: string) => ({
      ...node(folderId(5), "Home"),
      shared_space: { owner },
    });
    expect(locationOf([theirs("Robin"), DOCS], SPACE_LIST, files.places)).toBe(
      "Shared with me / Robin / Docs",
    );
    expect(locationOf([theirs()], SPACE_LIST, files.places)).toBe(
      "Shared with me / Shared files",
    );
  });

  it("uses_only_the_names_it_is_given", () => {
    const names = locationOf([DOCS], SPACE_LIST, files.places);
    expect(names).not.toContain("Home");
    expect(names).not.toContain("Family");
  });
});

describe("Files search route", () => {
  it("the_query_and_the_scope_live_in_the_path", () => {
    expect(searchPath("mietver", null)).toBe("/search?q=mietver");
    expect(searchPath("mietver", DOCS.id)).toBe(
      `/search?q=mietver&in=${encodeURIComponent(DOCS.id)}`,
    );
    expect(searchPath("", null)).toBe("/search");
  });

  it("any_text_survives_the_round_trip", () => {
    for (const text of [
      "a&b=c",
      "100% #1 + 2",
      'Größe "x y" -z',
      "😀 ?q=1",
      "  spaced  ",
    ]) {
      const url = new URL(searchPath(text, DOCS.id), "http://stube.test");
      expect(
        parseSearchRoute({ path: url.pathname, query: url.searchParams }),
      ).toEqual({ text, folder: DOCS.id });
    }
  });

  it("only_the_search_path_is_a_search", () => {
    const empty = new URLSearchParams();
    expect(parseSearchRoute({ path: "/folder/x", query: empty })).toBeNull();
    expect(parseSearchRoute({ path: "/", query: empty })).toBeNull();
    expect(parseSearchRoute({ path: "/search", query: empty })).toEqual({
      text: "",
      folder: null,
    });
  });

  it("a_scope_that_is_not_a_folder_id_is_dropped", () => {
    const query = new URLSearchParams({ q: "x", in: "../../etc" });
    expect(parseSearchRoute({ path: "/search", query })).toEqual({
      text: "x",
      folder: null,
    });
  });
});

describe("Files search places go stale", () => {
  const inDocs = hit(fileId(10), "tax.pdf");
  const answers = (calls: { path: number }) => ({
    [searchKey({ q: "tax" })]: page([inDocs]),
    [pathPath(inDocs.id)]: () => {
      calls.path += 1;
      return Response.json({ items: calls.path === 1 ? [ROOT, DOCS] : [ROOT] });
    },
  });

  it("names_the_folder_a_hit_is_in_by_its_id", async () => {
    const { search } = harness({
      [searchKey({ q: "tax" })]: page([inDocs]),
      [pathPath(inDocs.id)]: { items: [ROOT, DOCS] },
    });
    search.query("tax", null);
    await settle(200);
    expect(search.state.rows[0]?.parent).toBe(DOCS.id);
  });

  it("a_hit_without_a_visible_parent_has_none", async () => {
    const { search } = harness({
      [searchKey({ q: "tax" })]: page([inDocs]),
      [pathPath(inDocs.id)]: { items: [] },
    });
    search.query("tax", null);
    await settle(200);
    expect(search.state.rows[0]).toMatchObject({
      location: "Shared with me",
      parent: null,
    });
  });

  it("forgetting_the_places_asks_again_for_the_rows_shown", async () => {
    const calls = { path: 0 };
    const { search } = harness(answers(calls));
    search.query("tax", null);
    await settle(200);
    expect(search.state.rows[0]?.location).toBe("Home / Docs");
    search.forgetPlaces();
    await settle(0);
    expect(calls.path).toBe(2);
    expect(search.state.rows[0]?.location).toBe("Home");
    expect(search.state.rows[0]?.parent).toBe(HOME);
  });

  it("a_place_older_than_half_a_minute_is_asked_again_by_the_next_search", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
    const calls = { path: 0 };
    const { search } = harness({
      ...answers(calls),
      [searchKey({ q: "taxe" })]: page([inDocs]),
    });
    search.query("tax", null);
    await settle(200);
    await settle(31_000);
    search.query("taxe", null);
    await settle(200);
    expect(calls.path).toBe(2);
    expect(search.state.rows[0]?.location).toBe("Home");
  });

  it("forgetting_with_nothing_shown_asks_for_nothing", async () => {
    const calls = { path: 0 };
    const { search } = harness(answers(calls));
    search.forgetPlaces();
    await settle(0);
    expect(calls.path).toBe(0);
  });
});
