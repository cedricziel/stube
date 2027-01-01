import { ProblemError, type ApiAccess } from "@stube/sdk";
import { describe, expect, it, vi } from "vitest";
import { createRemoveKeyHolder, removeFromAlbum } from "../src/albums.ts";
import {
  removeAnswer,
  removeFailure,
  bulkRemoveFailure,
  removeSummary,
} from "../src/album-photo-text.ts";
import { albumPhotosEn } from "../src/texts/album-photos-en.ts";

const ID = "stube:photos:album:00000000-0000-7000-8000-000000000001";
const P = (n: number) =>
  `stube:photos:asset:00000000-0000-7000-8000-${String(n).padStart(12, "0")}`;

function api(respond: () => Response) {
  const fetch = vi.fn<ApiAccess["fetch"]>(() => Promise.resolve(respond()));
  return { fetch, mediaUrl: (path: string) => path } satisfies ApiAccess & {
    fetch: unknown;
  };
}
const problem = (status: number) =>
  new ProblemError(
    { type: "urn:stube:problem:internal", title: "Failed", status },
    new Response(null, { status }),
  );

describe("removeFromAlbum", () => {
  it("posts_the_photos_once_each_in_a_fixed_order_under_the_key", async () => {
    const access = api(
      () => new Response(JSON.stringify({ removed: [P(1)], skipped: [] })),
    );

    const result = await removeFromAlbum(access, ID, [P(2), P(1), P(2)], "k1");

    const [url, init] = access.fetch.mock.calls[0] ?? [];
    expect(url).toBe(
      "/api/photos/v1/albums/00000000-0000-7000-8000-000000000001/assets/remove",
    );
    expect(init?.method).toBe("POST");
    expect(new Headers(init?.headers).get("idempotency-key")).toBe('"k1"');
    expect(JSON.parse(typeof init?.body === "string" ? init.body : "")).toEqual(
      {
        assets: [P(1), P(2)],
      },
    );
    expect(result.removed).toEqual([P(1)]);
  });

  it("a_refusal_is_a_problem", async () => {
    const access = api(
      () =>
        new Response(
          JSON.stringify({
            type: "urn:stube:problem:not-found",
            title: "Gone",
            status: 404,
          }),
          {
            status: 404,
            headers: { "content-type": "application/problem+json" },
          },
        ),
    );

    await expect(
      removeFromAlbum(access, ID, [P(1)], "k"),
    ).rejects.toBeInstanceOf(ProblemError);
  });
});

describe("removeAnswer and removeFailure", () => {
  it("a_removed_photo_is_removed_and_a_skipped_one_is_gone", () => {
    expect(removeAnswer({ removed: [P(1)], skipped: [] }, P(1))).toEqual({
      kind: "removed",
      message: albumPhotosEn.removed,
    });
    expect(
      removeAnswer(
        { removed: [], skipped: [{ id: P(1), reason: "not-found" }] },
        P(1),
      ),
    ).toEqual({
      kind: "gone",
      message: albumPhotosEn.notInAlbum,
    });
  });

  it("an_answer_that_names_neither_is_a_failure", () => {
    expect(removeAnswer({ removed: [P(2)], skipped: [] }, P(1)).kind).toBe(
      "failed",
    );
  });

  it("a_missing_or_forbidden_album_is_said_to_be_gone_anything_else_is_a_failure_to_remove", () => {
    expect(removeFailure(problem(404)).message).toBe(
      "This album isn't available any more",
    );
    expect(removeFailure(problem(403)).message).toBe(
      "This album isn't available any more",
    );
    expect(removeFailure(problem(503)).message).toBe(
      "The photo couldn't be removed from the album",
    );
    expect(removeFailure(new Error("offline")).message).toBe(
      "The photo couldn't be removed from the album",
    );
  });
});

describe("createRemoveKeyHolder", () => {
  it("the_same_album_and_photos_keep_a_key_in_any_order_and_a_change_or_release_gets_a_new_one", () => {
    let n = 0;
    const keys = createRemoveKeyHolder(() => `k${String(++n)}`);

    expect(keys.keyFor(ID, [P(2), P(1)])).toBe("k1");
    expect(keys.keyFor(ID, [P(1), P(2), P(1)])).toBe("k1");
    expect(keys.keyFor(ID, [P(1)])).toBe("k2");
    keys.release("k1");
    expect(keys.keyFor(ID, [P(1)])).toBe("k2");
    keys.release("k2");
    expect(keys.keyFor(ID, [P(1)])).toBe("k3");
  });
});

describe("removeSummary", () => {
  const skipped = (n: number) => ({ id: P(n), reason: "not-found" as const });

  it("is_made_only_from_what_the_server_answered", () => {
    expect(removeSummary({ removed: [P(1)], skipped: [] })).toBe(
      "Removed 1 photo from this album. It's still in your library.",
    );
    expect(
      removeSummary({ removed: [P(1), P(2), P(3)], skipped: [skipped(4)] }),
    ).toBe(
      "Removed 3 photos from this album. 1 photo was no longer in it. They're still in your library.",
    );
    expect(
      removeSummary({ removed: [], skipped: [skipped(1), skipped(2)] }),
    ).toBe("2 photos were no longer in it.");
    expect(removeSummary({ removed: [P(1)], skipped: [] }, 2)).toBe(
      "Removed 1 photo from this album. 2 photos already being removed were left out. It's still in your library.",
    );
    expect(removeSummary({ removed: [], skipped: [] })).toBe(
      "No photos were removed from this album.",
    );
  });
});

describe("bulkRemoveFailure", () => {
  it("says_the_servers_title_unless_the_album_is_gone_or_there_is_none", () => {
    const titled = (status: number, type = "urn:stube:problem:internal") =>
      new ProblemError(
        { type, title: "Down for now", status },
        new Response(null, { status }),
      );
    expect(bulkRemoveFailure(titled(503))).toBe("Down for now");
    expect(bulkRemoveFailure(titled(404))).toBe(
      "This album isn't available any more",
    );
    expect(bulkRemoveFailure(titled(500, "about:blank"))).toBe(
      "The photo couldn't be removed from the album",
    );
    expect(bulkRemoveFailure(new Error("offline"))).toBe(
      "The photo couldn't be removed from the album",
    );
  });
});
