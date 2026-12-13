import { describe, expect, it } from "vitest";
import { ProblemError } from "@stube/sdk";
import {
  COVER_ALREADY_MESSAGE,
  COVER_CONFLICT_MESSAGE,
  coverEdit,
  coverFailure,
  createEditKeyHolder,
  updateAlbum,
  type AlbumEdit,
} from "../src/albums.ts";
import { A, id } from "./album-cover-helpers.ts";
import { json } from "./albums-helpers.ts";

const refused = (status: number, errors: unknown[] = []) =>
  new ProblemError(
    { type: "urn:stube:problem:validation", title: "Nope", status, errors },
    new Response(null, { status }),
  );

describe("coverEdit", () => {
  it("sends_the_photo_alone_and_nothing_for_the_cover_it_is", () => {
    expect(coverEdit({ cover: id(1) }, id(2))).toEqual({ cover: id(2) });
    expect(coverEdit({ cover: null }, id(2))).toEqual({ cover: id(2) });
    expect(coverEdit({ cover: id(2) }, id(2))).toEqual({});
    expect(COVER_ALREADY_MESSAGE).toBe("This photo is already the album cover.");
  });

  it("clears_with_an_explicit_null_and_sends_nothing_when_there_is_no_cover_to_clear", () => {
    expect(coverEdit({ cover: id(1) }, null)).toEqual({ cover: null });
    expect("cover" in coverEdit({ cover: id(1) }, null)).toBe(true);
    expect(coverEdit({ cover: null }, null)).toEqual({});
    expect("cover" in coverEdit({ cover: null }, null)).toBe(false);
  });

  it("words_a_conflict_as_a_choice_the_member_makes_again", () => {
    expect(COVER_CONFLICT_MESSAGE).toBe("The album was changed elsewhere. Choose the cover again.");
  });
});

describe("coverFailure", () => {
  it("tells_stale_from_the_rest_and_words_each_refusal", () => {
    expect(coverFailure(refused(412))).toEqual({ kind: "stale" });
    expect(coverFailure(refused(404))).toEqual({
      kind: "failed",
      message: "This album isn't available any more",
    });
    expect(coverFailure(refused(403)).kind).toBe("failed");
    expect(
      coverFailure(refused(400, [{ pointer: "/cover", detail: "a cover is a photo you see" }])),
    ).toEqual({ kind: "failed", message: "That photo can't be the album cover" });
    expect(coverFailure(new TypeError("offline"))).toEqual({
      kind: "failed",
      message: "The cover couldn't be set. Try again.",
    });
    expect(coverFailure(refused(503))).toEqual({
      kind: "failed",
      message: "The cover couldn't be set. Try again.",
    });
  });
});

describe("updateAlbum with a cover", () => {
  it("patches_the_cover_with_the_revision_and_a_key_and_a_null_goes_out_as_null", async () => {
    const sent: { init?: RequestInit; url: string }[] = [];
    const api = {
      fetch: (url: string, init?: RequestInit) => {
        sent.push({ url, ...(init ? { init } : {}) });
        return Promise.resolve(json({ revision: 4 }));
      },
    };
    const edit: AlbumEdit = { cover: id(2) };

    await updateAlbum(api as never, A, 3, edit, "k1");
    await updateAlbum(api as never, A, 4, { cover: null }, "k2");

    expect(sent[0]?.init?.method).toBe("PATCH");
    expect(new Headers(sent[0]?.init?.headers).get("if-match")).toBe('"3"');
    expect(new Headers(sent[0]?.init?.headers).get("idempotency-key")).toBe('"k1"');
    expect(sent[0]?.init?.body).toBe(JSON.stringify({ cover: id(2) }));
    expect(sent[1]?.init?.body).toBe('{"cover":null}');
  });

  it("the_three_body_shapes_are_a_photo_an_explicit_null_and_no_cover_key_at_all", async () => {
    const bodies: unknown[] = [];
    const api = {
      fetch: (_url: string, init?: RequestInit) => {
        bodies.push(init?.body);
        return Promise.resolve(json({ revision: 9 }));
      },
    };
    const shown = { cover: id(1) };

    await updateAlbum(api as never, A, 3, coverEdit(shown, id(2)), "k1");
    await updateAlbum(api as never, A, 3, coverEdit(shown, null), "k2");
    await updateAlbum(api as never, A, 3, { title: "Trip", ...coverEdit(shown, id(1)) }, "k3");

    expect(bodies).toEqual([
      JSON.stringify({ cover: id(2) }),
      '{"cover":null}',
      '{"title":"Trip"}',
    ]);
  });

  it("the_same_cover_edit_keeps_its_key_and_another_revision_or_photo_gets_a_new_one", () => {
    let next = 0;
    const holder = createEditKeyHolder(() => `key-${String((next += 1))}`);

    const first = holder.keyFor(A, 1, { cover: id(2) });

    expect(holder.keyFor(A, 1, { cover: id(2) })).toBe(first);
    expect(holder.keyFor(A, 2, { cover: id(2) })).not.toBe(first);
    const third = holder.keyFor(A, 2, { cover: id(3) });
    holder.release(third);
    expect(holder.keyFor(A, 2, { cover: id(3) })).not.toBe(third);
  });
});
