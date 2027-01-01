import { ProblemError, type ApiAccess, type SessionInfo } from "@stube/sdk";
import { describe, expect, it, vi } from "vitest";
import {
  type AlbumDraft,
  canUseAlbums,
  coverUrl,
  createAlbum,
  createKeyHolder,
  listAlbums,
  retriesWithSameKey,
  serverFieldErrors,
} from "../src/albums.ts";
import { validateDraft } from "../src/album-text.ts";
import { albumsEn } from "../src/texts/albums-en.ts";

const ALBUM = "stube:photos:album:00000000-0000-7000-8000-000000000001";
const ASSET = "stube:photos:asset:00000000-0000-7000-8000-000000000002";

const summary = (extra: Record<string, unknown> = {}) => ({
  id: ALBUM,
  title: "Summer",
  description: "",
  count: 2,
  cover: ASSET,
  role: "owner",
  shared: false,
  updated_at: "2026-07-12T10:00:00Z",
  ...extra,
});

const reply = (
  body: unknown,
  init: ResponseInit = {},
  type = "application/json",
): Response =>
  new Response(JSON.stringify(body), {
    status: 200,
    headers: { "content-type": type },
    ...init,
  });

const sentBody = (init: RequestInit | undefined): unknown =>
  JSON.parse(typeof init?.body === "string" ? init.body : "null");

function api(respond: (path: string, init?: RequestInit) => Response) {
  const fetch = vi.fn((path: string, init?: RequestInit) =>
    Promise.resolve(respond(path, init)),
  );
  return { fetch, mediaUrl: (path: string) => path } satisfies ApiAccess & {
    fetch: unknown;
  };
}

const session = (kind: "user" | "link", role: string): SessionInfo => ({
  kind,
  accountId: kind === "user" ? "stube:core:account:1" : null,
  householdId: "stube:core:household:1",
  role,
  displayName: "",
  locale: "en",
  timeZone: "UTC",
  scopes: [],
});

describe("listAlbums", () => {
  it("list_requests_owned_filter_and_cursor", async () => {
    const access = api(() => reply({ items: [], next_cursor: null }));
    await listAlbums(access, null, new AbortController().signal);
    await listAlbums(access, "c u/r", new AbortController().signal);
    expect(access.fetch.mock.calls.map(([path]) => path)).toEqual([
      "/api/photos/v1/albums?filter=owned",
      "/api/photos/v1/albums?filter=owned&cursor=c+u%2Fr",
    ]);
  });

  it("list_parses_cover_and_count", async () => {
    const access = api(() =>
      reply({
        items: [summary(), summary({ id: `${ALBUM}2`, cover: null, count: 0 })],
        next_cursor: "n",
      }),
    );
    const page = await listAlbums(access, null, new AbortController().signal);
    expect(page.nextCursor).toBe("n");
    expect(
      page.items.map((album) => [album.title, album.count, album.cover]),
    ).toEqual([
      ["Summer", 2, ASSET],
      ["Summer", 0, null],
    ]);
  });

  it("list_throws_the_problem", async () => {
    const access = api(() =>
      reply(
        {
          type: "urn:stube:problem:photos:library-too-large",
          title: "Library too large",
          status: 503,
        },
        { status: 503 },
        "application/problem+json",
      ),
    );
    await expect(
      listAlbums(access, null, new AbortController().signal),
    ).rejects.toMatchObject({
      title: "Library too large",
      status: 503,
    });
  });
});

describe("createAlbum", () => {
  const created = {
    id: ALBUM,
    title: "Summer",
    description: "Sea",
    cover: null,
    sort: "taken_desc",
    revision: 1,
    role: "owner",
    created_at: "2026-07-12T10:00:00Z",
    updated_at: "2026-07-12T10:00:00Z",
  };

  it("create_sends_idempotency_key_and_body", async () => {
    const access = api(() => reply(created, { status: 201 }));
    const album = await createAlbum(
      access,
      { title: " Summer ", description: "Sea" },
      "key-1",
    );
    const [path, init] = access.fetch.mock.calls[0] ?? [];
    expect(path).toBe("/api/photos/v1/albums");
    expect(init?.method).toBe("POST");
    expect(new Headers(init?.headers).get("idempotency-key")).toBe('"key-1"');
    expect(new Headers(init?.headers).get("content-type")).toBe(
      "application/json",
    );
    expect(sentBody(init)).toEqual({ title: "Summer", description: "Sea" });
    expect(album).toMatchObject({
      id: ALBUM,
      title: "Summer",
      count: 0,
      cover: null,
      shared: false,
    });
  });

  it("create_omits_an_empty_description", async () => {
    const access = api(() => reply(created, { status: 201 }));
    await createAlbum(access, { title: "Summer", description: "" }, "key-1");
    expect(sentBody(access.fetch.mock.calls[0]?.[1])).toEqual({
      title: "Summer",
    });
  });

  it("create_throws_the_problem", async () => {
    const access = api(() =>
      reply(
        {
          type: "urn:stube:problem:forbidden",
          title: "Forbidden",
          status: 403,
        },
        { status: 403 },
        "application/problem+json",
      ),
    );
    await expect(
      createAlbum(access, { title: "x", description: "" }, "k"),
    ).rejects.toBeInstanceOf(ProblemError);
  });
});

describe("createKeyHolder", () => {
  it("retry_reuses_key_for_same_body", () => {
    let n = 0;
    const holder = createKeyHolder(() => `key-${String(++n)}`);
    const first = holder.keyFor({ title: "A", description: "" });
    expect(holder.keyFor({ title: "A", description: "" })).toBe(first);
    expect(n).toBe(1);
  });

  it("changed_body_gets_new_key", () => {
    let n = 0;
    const holder = createKeyHolder(() => `key-${String(++n)}`);
    const first = holder.keyFor({ title: "A", description: "" });
    expect(holder.keyFor({ title: "B", description: "" })).not.toBe(first);
    expect(holder.keyFor({ title: "A", description: "" })).not.toBe(first);
  });

  it("reset_gives_a_new_key", () => {
    let n = 0;
    const holder = createKeyHolder(() => `key-${String(++n)}`);
    const first = holder.keyFor({ title: "A", description: "" });
    holder.reset();
    expect(holder.keyFor({ title: "A", description: "" })).not.toBe(first);
  });
});

/** The errors of a draft that validation rejects. */
const rejected = (draft: AlbumDraft): object => {
  const result = validateDraft(draft);
  return result.ok ? {} : result.errors;
};

describe("validateDraft", () => {
  it("validate_trims_and_bounds_title_and_description", () => {
    expect(validateDraft({ title: "  Summer  ", description: "" })).toEqual({
      ok: true,
      value: { title: "Summer", description: "" },
    });
    expect(rejected({ title: "   ", description: "" })).toHaveProperty("title");
    expect(
      rejected({ title: "x".repeat(201), description: "" }),
    ).toHaveProperty("title");
    expect(validateDraft({ title: "x".repeat(200), description: "" }).ok).toBe(
      true,
    );
    expect(
      rejected({ title: "a", description: "d".repeat(2001) }),
    ).toHaveProperty("description");
    expect(
      validateDraft({ title: "a", description: "d".repeat(2000) }).ok,
    ).toBe(true);
  });
});

describe("serverFieldErrors", () => {
  const problem = (errors: unknown) =>
    new ProblemError(
      {
        type: "urn:stube:problem:validation",
        title: "Validation failed",
        status: 400,
        errors,
      },
      new Response(null, { status: 400 }),
    );

  it("server_validation_maps_pointers", () => {
    expect(
      serverFieldErrors(
        problem([
          { pointer: "/title", detail: "a title is 1 to 200 characters" },
          { pointer: "/description", detail: "too long" },
          { pointer: "", detail: "unknown field" },
        ]),
      ),
    ).toEqual({
      title: "a title is 1 to 200 characters",
      description: "too long",
      other: "unknown field",
    });
  });
});

describe("the count of an album", () => {
  it("count_label_singular_plural", () => {
    expect([0, 1, 2, 1234].map(albumsEn.items)).toEqual([
      "0 items",
      "1 item",
      "2 items",
      "1,234 items",
    ]);
  });
});

describe("canUseAlbums", () => {
  it("can_use_albums_allowlist", () => {
    for (const role of ["owner", "admin", "member"])
      expect(canUseAlbums(session("user", role))).toBe(true);
    for (const role of ["guest", "", "viewer", "OWNER"])
      expect(canUseAlbums(session("user", role))).toBe(false);
    expect(canUseAlbums(session("link", "member"))).toBe(false);
  });
});

describe("coverUrl", () => {
  it("cover_thumbnail_url_has_no_version", () => {
    const access = api(() => reply({}));

    expect(coverUrl(access, ASSET)).toBe(
      "/api/photos/v1/assets/00000000-0000-7000-8000-000000000002/thumbnail/thumb",
    );
  });
});

describe("retriesWithSameKey", () => {
  const failure = (status: number, type = "urn:stube:problem:internal") =>
    new ProblemError(
      { type, title: "Failed", status },
      new Response(null, { status }),
    );

  it("same_key_only_when_the_answer_was_not_stored", () => {
    // No answer, a 5xx, and the answers the gateway never stores: a 429 (answered before the
    // idempotency layer) and the 409 for a request with this key that is still running.
    expect(retriesWithSameKey(new TypeError("offline"))).toBe(true);
    expect(retriesWithSameKey(new DOMException("aborted", "AbortError"))).toBe(
      true,
    );
    expect(retriesWithSameKey(failure(500))).toBe(true);
    expect(retriesWithSameKey(failure(503))).toBe(true);
    expect(retriesWithSameKey(failure(409, "urn:stube:problem:conflict"))).toBe(
      true,
    );
    expect(
      retriesWithSameKey(failure(429, "urn:stube:problem:rate-limited")),
    ).toBe(true);
    // Every other answer is stored and would only be replayed.
    expect(
      retriesWithSameKey(failure(400, "urn:stube:problem:validation")),
    ).toBe(false);
    expect(
      retriesWithSameKey(failure(403, "urn:stube:problem:forbidden")),
    ).toBe(false);
    expect(
      retriesWithSameKey(
        failure(409, "urn:stube:problem:photos:album-conflict"),
      ),
    ).toBe(false);
    expect(
      retriesWithSameKey(
        failure(422, "urn:stube:problem:idempotency-key-reused"),
      ),
    ).toBe(false);
  });
});
