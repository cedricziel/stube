import { ProblemError, type ApiAccess } from "@stube/sdk";
import { describe, expect, it, vi } from "vitest";
import {
  addSummary,
  addToAlbum,
  albumPath,
  canonicalAssetIds,
  createAddKeyHolder,
  getAlbum,
  listAlbumAssets,
  parseAlbumRoute,
  retriesWithSameKey,
  type AddResult,
} from "../src/albums.ts";

const UUID = "00000000-0000-7000-8000-000000000001";
const ALBUM = `stube:photos:album:${UUID}`;
const asset = (n: number) =>
  `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;

const reply = (body: unknown, init: ResponseInit = {}): Response =>
  new Response(JSON.stringify(body), {
    status: 200,
    headers: { "content-type": "application/json" },
    ...init,
  });

const problem = (
  status: number,
  type = "urn:stube:problem:internal",
  title = "Nope",
): Response =>
  new Response(JSON.stringify({ type, title, status }), {
    status,
    headers: { "content-type": "application/problem+json" },
  });

function api(respond: (path: string, init?: RequestInit) => Response) {
  const fetch = vi.fn((path: string, init?: RequestInit) =>
    Promise.resolve(respond(path, init)),
  );
  return { fetch, mediaUrl: (path: string) => path } satisfies ApiAccess & {
    fetch: unknown;
  };
}

const sentBody = (init: RequestInit | undefined): unknown =>
  JSON.parse(typeof init?.body === "string" ? init.body : "null");

const item = (n: number) => ({
  id: asset(n),
  taken_local: "2026-07-12 10:00:00.0",
  w: 320,
  h: 240,
  kind: "photo",
  favourite: false,
  archived: false,
  has_motion: false,
  thumbhash: null,
  thumb_v: "1",
});

describe("getAlbum", () => {
  it("get_album_requests_local_uuid_path", async () => {
    const access = api(() =>
      reply({
        id: ALBUM,
        title: "Summer",
        description: "",
        cover: null,
        sort: "taken_desc",
        revision: 3,
        role: "owner",
        updated_at: "2026-07-12T10:00:00Z",
      }),
    );

    const album = await getAlbum(access, ALBUM, new AbortController().signal);

    expect(access.fetch.mock.calls[0]?.[0]).toBe(
      `/api/photos/v1/albums/${UUID}`,
    );
    expect(album.title).toBe("Summer");
    expect(album.sort).toBe("taken_desc");
  });

  it("get_album_failure_is_a_problem_with_its_title", async () => {
    const access = api(() =>
      problem(404, "urn:stube:problem:not-found", "Not found"),
    );

    const error = await getAlbum(
      access,
      ALBUM,
      new AbortController().signal,
    ).catch((e: unknown) => e);

    expect(error).toBeInstanceOf(ProblemError);
    expect((error as ProblemError).status).toBe(404);
    expect((error as ProblemError).title).toBe("Not found");
  });

  it("get_album_failure_without_a_problem_body_names_the_album", async () => {
    const access = api(() => new Response("oops", { status: 502 }));

    const error = await getAlbum(
      access,
      ALBUM,
      new AbortController().signal,
    ).catch((e: unknown) => e);

    expect((error as ProblemError).title).toBe("The album could not be loaded");
  });
});

describe("listAlbumAssets", () => {
  it.each([
    ["an empty object", {}],
    ["a null list", { items: null, next_cursor: null }],
    ["a list that is no array", { items: "photos", next_cursor: null }],
    ["a null body", null],
  ])("malformed_assets_page_is_a_problem (%s)", async (_, body) => {
    const access = api(() => reply(body));

    const error = await listAlbumAssets(
      access,
      ALBUM,
      null,
      new AbortController().signal,
    ).catch((e: unknown) => e);

    expect(error).toBeInstanceOf(ProblemError);
    expect((error as ProblemError).title).toBe(
      "The photos could not be loaded",
    );
  });

  it("list_album_assets_maps_the_page_and_never_asks_for_hidden", async () => {
    const access = api(() =>
      reply({ items: [item(1), item(2)], next_cursor: "c1" }),
    );

    const page = await listAlbumAssets(
      access,
      ALBUM,
      null,
      new AbortController().signal,
    );

    const path = String(access.fetch.mock.calls[0]?.[0]);
    expect(path).toBe(`/api/photos/v1/albums/${UUID}/assets`);
    expect(path).not.toContain("hidden");
    expect(page.items.map((asset) => asset.id)).toEqual([asset(1), asset(2)]);
    expect(page.nextCursor).toBe("c1");
  });

  it("list_album_assets_sends_the_cursor_and_ends_on_null", async () => {
    const access = api(() => reply({ items: [item(3)], next_cursor: null }));

    const page = await listAlbumAssets(
      access,
      ALBUM,
      "a b&c",
      new AbortController().signal,
    );

    expect(access.fetch.mock.calls[0]?.[0]).toBe(
      `/api/photos/v1/albums/${UUID}/assets?cursor=a+b%26c&limit=200`,
    );
    expect(page.nextCursor).toBeNull();
  });

  it("list_album_assets_failure_names_the_photos", async () => {
    const access = api(() => new Response("", { status: 503 }));

    const error = await listAlbumAssets(
      access,
      ALBUM,
      null,
      new AbortController().signal,
    ).catch((e: unknown) => e);

    expect((error as ProblemError).status).toBe(503);
    expect((error as ProblemError).title).toBe(
      "The photos could not be loaded",
    );
  });

  it("list_album_assets_passes_the_abort_signal", async () => {
    const access = api(() => reply({ items: [], next_cursor: null }));
    const controller = new AbortController();

    await listAlbumAssets(access, ALBUM, null, controller.signal);

    expect(access.fetch.mock.calls[0]?.[1]?.signal).toBe(controller.signal);
  });
});

describe("addToAlbum", () => {
  it("add_posts_the_ids_with_a_quoted_key", async () => {
    const access = api(() => reply({ added: [asset(1)], skipped: [] }));

    const result = await addToAlbum(access, ALBUM, [asset(1), asset(2)], "k1");

    const [path, init] = access.fetch.mock.calls[0] ?? [];
    expect(path).toBe(`/api/photos/v1/albums/${UUID}/assets`);
    expect(init?.method).toBe("POST");
    expect(new Headers(init?.headers).get("idempotency-key")).toBe('"k1"');
    expect(sentBody(init)).toEqual({ assets: [asset(1), asset(2)] });
    expect(result).toEqual({ added: [asset(1)], skipped: [] });
  });

  it("add_failure_is_a_problem_with_its_title", async () => {
    const access = api(() =>
      problem(409, "urn:stube:problem:photos:album-limit", "The album is full"),
    );

    const error = await addToAlbum(access, ALBUM, [asset(1)], "k1").catch(
      (e: unknown) => e,
    );

    expect((error as ProblemError).type).toBe(
      "urn:stube:problem:photos:album-limit",
    );
    expect((error as ProblemError).title).toBe("The album is full");
  });

  it("add_failure_without_a_problem_body_names_the_add", async () => {
    const access = api(() => new Response("", { status: 500 }));

    const error = await addToAlbum(access, ALBUM, [asset(1)], "k1").catch(
      (e: unknown) => e,
    );

    expect((error as ProblemError).title).toBe("The photos could not be added");
  });
});

describe("createAddKeyHolder", () => {
  const holder = () => {
    let n = 0;
    return createAddKeyHolder(() => `key-${String((n += 1))}`);
  };

  it("add_key_is_reused_for_the_same_album_and_photos", () => {
    const keys = holder();

    expect(keys.keyFor(ALBUM, [asset(1), asset(2)])).toBe("key-1");
    expect(keys.keyFor(ALBUM, [asset(2), asset(1), asset(1)])).toBe("key-1");
  });

  it("add_key_is_renewed_for_another_photo_set_or_album", () => {
    const keys = holder();
    keys.keyFor(ALBUM, [asset(1)]);

    expect(keys.keyFor(ALBUM, [asset(1), asset(2)])).toBe("key-2");
    expect(
      keys.keyFor(`stube:photos:album:${UUID.replace(/1$/, "9")}`, [
        asset(1),
        asset(2),
      ]),
    ).toBe("key-3");
  });

  it("add_key_is_renewed_after_reset", () => {
    const keys = holder();
    keys.keyFor(ALBUM, [asset(1)]);

    keys.reset();

    expect(keys.keyFor(ALBUM, [asset(1)])).toBe("key-2");
  });

  it("add_retries_with_the_same_key_as_create_does", () => {
    const failed = (status: number, type: string) =>
      new ProblemError(
        { type, title: "t", status },
        new Response(null, { status }),
      );

    expect(retriesWithSameKey(new TypeError("network"))).toBe(true);
    expect(retriesWithSameKey(failed(500, "urn:stube:problem:internal"))).toBe(
      true,
    );
    expect(
      retriesWithSameKey(failed(429, "urn:stube:problem:rate-limited")),
    ).toBe(true);
    expect(retriesWithSameKey(failed(409, "urn:stube:problem:conflict"))).toBe(
      true,
    );
    expect(
      retriesWithSameKey(failed(409, "urn:stube:problem:photos:album-limit")),
    ).toBe(false);
    expect(
      retriesWithSameKey(failed(400, "urn:stube:problem:validation")),
    ).toBe(false);
    expect(retriesWithSameKey(failed(404, "urn:stube:problem:not-found"))).toBe(
      false,
    );
  });
});

describe("an add and its retry", () => {
  const OTHER = `stube:photos:album:${UUID.replace(/1$/, "9")}`;

  /** The caller's loop: a key for the album and photos, then the add, with every request kept. */
  function adder(...answers: (Response | Error)[]) {
    const requests: { readonly key: string; readonly body: string }[] = [];
    const fetch = vi.fn((_path: string, init?: RequestInit) => {
      const headers = new Headers(init?.headers);
      requests.push({
        key: headers.get("idempotency-key") ?? "",
        body: typeof init?.body === "string" ? init.body : "",
      });
      const answer =
        answers[requests.length - 1] ?? reply({ added: [], skipped: [] });
      return answer instanceof Error
        ? Promise.reject(answer)
        : Promise.resolve(answer);
    });
    const keys = createAddKeyHolder(() => `key-${String(requests.length + 1)}`);
    const access = {
      fetch,
      mediaUrl: (path: string) => path,
    } satisfies ApiAccess;
    return {
      requests,
      send: (album: string, ids: readonly string[]) =>
        addToAlbum(access, album, ids, keys.keyFor(album, ids)),
    };
  }

  it("add_retry_after_lost_response_sends_identical_body_and_key", async () => {
    const add = adder(new TypeError("network"));

    await add.send(ALBUM, [asset(2), asset(1)]).catch(() => undefined);
    await add.send(ALBUM, [asset(1), asset(2), asset(1)]);

    expect(add.requests).toHaveLength(2);
    expect(add.requests[1]?.key).toBe('"key-1"');
    expect(add.requests[1]?.key).toBe(add.requests[0]?.key);
    expect(add.requests[1]?.body).toBe(add.requests[0]?.body);
  });

  it("changed_asset_set_renews_key", async () => {
    const add = adder();

    await add.send(ALBUM, [asset(1), asset(2)]);
    await add.send(ALBUM, [asset(1), asset(2), asset(3)]);

    expect(add.requests[0]?.key).toBe('"key-1"');
    expect(add.requests[1]?.key).toBe('"key-2"');
    expect(add.requests[1]?.body).not.toBe(add.requests[0]?.body);
  });

  it("changed_album_renews_key", async () => {
    const add = adder();

    await add.send(ALBUM, [asset(1), asset(2)]);
    await add.send(OTHER, [asset(1), asset(2)]);

    expect(add.requests[0]?.key).toBe('"key-1"');
    expect(add.requests[1]?.key).toBe('"key-2"');
  });

  it("add_body_is_canonical", async () => {
    const add = adder();

    await add.send(ALBUM, [asset(3), asset(1), asset(3), asset(2)]);

    expect(add.requests[0]?.body).toBe(
      JSON.stringify({ assets: [asset(1), asset(2), asset(3)] }),
    );
  });

  it("canonical_asset_ids_dedupes_and_sorts_without_touching_the_input", () => {
    const ids = [asset(2), asset(1), asset(2)];

    expect(canonicalAssetIds(ids)).toEqual([asset(1), asset(2)]);
    expect(ids).toEqual([asset(2), asset(1), asset(2)]);
  });
});

describe("addSummary", () => {
  const skipped = (
    n: number,
    reason: AddResult["skipped"][number]["reason"],
  ) => ({ id: asset(n), reason });

  it("add_summary_counts_added_photos", () => {
    expect(addSummary({ added: [asset(1)], skipped: [] })).toBe(
      "Added 1 photo.",
    );
    expect(addSummary({ added: [asset(1), asset(2)], skipped: [] })).toBe(
      "Added 2 photos.",
    );
  });

  it("add_summary_words_not_found_and_forbidden_alike", () => {
    expect(addSummary({ added: [], skipped: [skipped(1, "not-found")] })).toBe(
      "1 photo couldn't be added.",
    );
    expect(addSummary({ added: [], skipped: [skipped(1, "forbidden")] })).toBe(
      "1 photo couldn't be added.",
    );
    expect(
      addSummary({
        added: [asset(3)],
        skipped: [skipped(1, "not-found"), skipped(2, "forbidden")],
      }),
    ).toBe("Added 1 photo. 2 photos couldn't be added.");
  });

  it("add_summary_words_already_present_apart", () => {
    expect(
      addSummary({ added: [], skipped: [skipped(1, "already-present")] }),
    ).toBe("1 photo was already in the album.");
    expect(
      addSummary({
        added: [asset(4)],
        skipped: [
          skipped(1, "already-present"),
          skipped(2, "already-present"),
          skipped(3, "not-found"),
        ],
      }),
    ).toBe(
      "Added 1 photo. 2 photos were already in the album. 1 photo couldn't be added.",
    );
  });

  it("add_summary_of_nothing_says_so", () => {
    expect(addSummary({ added: [], skipped: [] })).toBe(
      "No photos were added.",
    );
  });
});

describe("album routes", () => {
  it("album_path_encodes_the_whole_id_as_one_segment", () => {
    expect(albumPath(ALBUM)).toBe(`/albums/${encodeURIComponent(ALBUM)}`);
    expect(albumPath(ALBUM)).not.toContain(":");
    expect(albumPath(ALBUM).split("/")).toHaveLength(3);
  });

  it("route_round_trips_a_valid_id", () => {
    expect(parseAlbumRoute(albumPath(ALBUM))).toEqual({
      kind: "detail",
      id: ALBUM,
    });
  });

  it("route_accepts_an_unencoded_id_and_a_trailing_slash", () => {
    expect(parseAlbumRoute(`/albums/${ALBUM}`)).toEqual({
      kind: "detail",
      id: ALBUM,
    });
    expect(parseAlbumRoute(`${albumPath(ALBUM)}/`)).toEqual({
      kind: "detail",
      id: ALBUM,
    });
  });

  it("route_of_the_list_is_the_list", () => {
    expect(parseAlbumRoute("/albums")).toEqual({ kind: "list" });
    expect(parseAlbumRoute("/albums/")).toEqual({ kind: "list" });
  });

  it("route_with_an_invalid_id_is_unavailable_and_never_throws", () => {
    for (const bad of [
      "/albums/not-an-album",
      `/albums/stube:photos:asset:${UUID}`,
      `/albums/stube:photos:album:${UUID.slice(0, -1)}`,
      `/albums/${encodeURIComponent(`${ALBUM}x`)}`,
      "/albums/%E0%A4%A",
      "/albums/%",
    ])
      expect(parseAlbumRoute(bad)).toEqual({ kind: "unavailable" });
  });

  it("route_with_an_extra_segment_is_unavailable", () => {
    expect(parseAlbumRoute(`${albumPath(ALBUM)}/photos`)).toEqual({
      kind: "unavailable",
    });
    expect(parseAlbumRoute(`/albums/stube/photos/album/${UUID}`)).toEqual({
      kind: "unavailable",
    });
  });

  it("route_with_an_encoded_slash_is_unavailable", () => {
    expect(
      parseAlbumRoute(
        `/albums/${encodeURIComponent(`stube:photos:album:${UUID}`).replace("%3A", "%2F")}`,
      ),
    ).toEqual({
      kind: "unavailable",
    });
    expect(parseAlbumRoute(`/albums/stube%2Fphotos%2Falbum%2F${UUID}`)).toEqual(
      { kind: "unavailable" },
    );
  });

  it("route_is_decoded_exactly_once", () => {
    expect(
      parseAlbumRoute(
        `/albums/${encodeURIComponent(encodeURIComponent(ALBUM))}`,
      ),
    ).toEqual({
      kind: "unavailable",
    });
  });

  it("route_outside_albums_is_not_an_album_route", () => {
    for (const other of [
      "/",
      "/timeline",
      "/asset",
      `/albumx/${ALBUM}`,
      `/albumsx/${ALBUM}`,
      `/x/albums/${ALBUM}`,
      "",
    ])
      expect(parseAlbumRoute(other)).toBeNull();
  });

  it("canonical_album_route_reads_like_the_albums_route", () => {
    const encoded = encodeURIComponent(ALBUM);
    expect(parseAlbumRoute(`/album/${encoded}`)).toEqual({
      kind: "detail",
      id: ALBUM,
    });
    expect(parseAlbumRoute(`/album/${encoded}/`)).toEqual({
      kind: "detail",
      id: ALBUM,
    });
    expect(parseAlbumRoute("/album")).toEqual({ kind: "unavailable" });
    expect(parseAlbumRoute(`/album/${encoded}/x`)).toEqual({
      kind: "unavailable",
    });
  });
});
