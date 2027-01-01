import { describe, expect, it } from "vitest";
import { ProblemError } from "@stube/sdk";
import {
  coverEdit,
  createEditKeyHolder,
  updateAlbum,
  type AlbumEdit,
} from "../src/albums.ts";
import { coverFailure } from "../src/album-photo-text.ts";
import { albumPhotosEn } from "../src/texts/album-photos-en.ts";
import { A, id } from "./album-cover-helpers.ts";
import { json } from "./albums-helpers.ts";

const refused = (status: number, errors: unknown[] = []) =>
  new ProblemError(
    { type: "urn:stube:problem:validation", title: "Nope", status, errors },
    new Response(null, { status }),
  );

describe("coverEdit", () => {
  it("a_choice_is_the_photo_and_a_clear_is_an_explicit_null", () => {
    expect(coverEdit(id(2))).toEqual({ cover: id(2) });
    expect(coverEdit(null)).toEqual({ cover: null });
    expect("cover" in coverEdit(null)).toBe(true);
  });

  it("words_a_conflict_as_a_choice_the_member_makes_again", () => {
    expect(albumPhotosEn.coverConflict).toBe(
      "The album was changed elsewhere. Choose the cover again.",
    );
  });
});

/**
 * An album as the server keeps it: the owner's `chosen` photo (or none), and the cover everyone
 * sees, which is that photo, else the newest one. The client sees only the shown cover.
 */
function storedAlbum(chosen: string | null, newest: string) {
  const state = { chosen, revision: 1 };
  const sent: { url: string; ifMatch: string | null; body: string }[] = [];
  const api = {
    fetch: (url: string, init?: RequestInit) => {
      const body = typeof init?.body === "string" ? init.body : "";
      sent.push({
        url,
        ifMatch: new Headers(init?.headers).get("if-match"),
        body,
      });
      const wanted = (JSON.parse(body) as { cover?: string | null }).cover;
      if (wanted !== undefined && wanted !== state.chosen) {
        state.chosen = wanted;
        state.revision += 1;
      }
      return Promise.resolve(
        json({ revision: state.revision, cover: state.chosen ?? newest }),
      );
    },
  };
  return { api, state, sent, shown: () => state.chosen ?? newest };
}

describe("choosing the cover is always sent", () => {
  it("the_photo_that_shows_as_the_cover_only_by_default_is_still_sent_and_stored", async () => {
    const album = storedAlbum(null, id(3));
    expect(album.shown()).toBe(id(3));

    await updateAlbum(album.api as never, A, 1, coverEdit(id(3)), "k1");

    expect(album.sent).toHaveLength(1);
    expect(album.sent[0]?.ifMatch).toBe('"1"');
    expect(album.sent[0]?.body).toBe(JSON.stringify({ cover: id(3) }));
    expect(album.state.chosen).toBe(id(3));
  });

  it("a_clear_is_sent_as_an_explicit_null_even_when_no_cover_was_ever_chosen", async () => {
    const album = storedAlbum(null, id(3));

    await updateAlbum(album.api as never, A, 1, coverEdit(null), "k1");

    expect(album.sent).toHaveLength(1);
    expect(album.sent[0]?.body).toBe('{"cover":null}');
  });

  it("choosing_the_chosen_cover_again_is_sent_and_the_server_answers_the_same_revision", async () => {
    const album = storedAlbum(id(2), id(3));

    const answer = await updateAlbum(
      album.api as never,
      A,
      1,
      coverEdit(id(2)),
      "k1",
    );

    expect(album.sent).toHaveLength(1);
    expect(album.sent[0]?.body).toBe(JSON.stringify({ cover: id(2) }));
    expect(answer.revision).toBe(1);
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
      coverFailure(
        refused(400, [
          { pointer: "/cover", detail: "a cover is a photo you see" },
        ]),
      ),
    ).toEqual({
      kind: "failed",
      message: "That photo can't be the album cover",
    });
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
    expect(new Headers(sent[0]?.init?.headers).get("idempotency-key")).toBe(
      '"k1"',
    );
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

    await updateAlbum(api as never, A, 3, coverEdit(id(2)), "k1");
    await updateAlbum(api as never, A, 3, coverEdit(null), "k2");
    await updateAlbum(api as never, A, 3, { title: "Trip" }, "k3");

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
