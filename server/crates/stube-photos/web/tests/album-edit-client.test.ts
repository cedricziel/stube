import { ProblemError, type ApiAccess } from "@stube/sdk";
import { describe, expect, it, vi } from "vitest";
import {
  type AlbumDetail,
  createEditKeyHolder,
  editBody,
  editFailure,
  updateAlbum,
} from "../src/albums.ts";

const ID = "stube:photos:album:00000000-0000-7000-8000-000000000001";

const detail = (extra: Partial<AlbumDetail> = {}): AlbumDetail => ({
  id: ID,
  title: "Summer",
  description: "Sun",
  cover: null,
  sort: "taken_desc",
  revision: 3,
  role: "owner",
  created_at: "2026-07-01T10:00:00Z",
  updated_at: "2026-07-12T10:00:00Z",
  ...extra,
});

const problem = (
  status: number,
  type = "urn:stube:problem:internal",
  errors: unknown = [],
) =>
  new ProblemError(
    { type, title: "Failed", status, errors },
    new Response(null, { status }),
  );

function api(respond: () => Response) {
  const fetch = vi.fn<ApiAccess["fetch"]>(() => Promise.resolve(respond()));
  return { fetch, mediaUrl: (path: string) => path } satisfies ApiAccess & {
    fetch: unknown;
  };
}

describe("editBody", () => {
  it("edit_sends_only_what_changed_with_the_title_trimmed", () => {
    expect(
      editBody(detail(), { title: "  Summer 2026 ", description: "Sun" }),
    ).toEqual({
      title: "Summer 2026",
    });
    expect(
      editBody(detail(), { title: "Summer", description: "Rain" }),
    ).toEqual({
      description: "Rain",
    });
    expect(editBody(detail(), { title: "Autumn", description: "" })).toEqual({
      title: "Autumn",
      description: "",
    });
  });

  it("edit_of_nothing_is_empty_and_never_names_a_field_as_null", () => {
    expect(
      editBody(detail(), { title: " Summer ", description: "Sun" }),
    ).toEqual({});
    const sent = JSON.stringify(
      editBody(detail(), { title: "A", description: "" }),
    );
    expect(sent).toBe('{"title":"A","description":""}');
    expect(sent).not.toContain("null");
  });
});

describe("updateAlbum", () => {
  it("patch_carries_the_revision_as_a_quoted_if_match_and_the_key_and_the_bytes", async () => {
    const access = api(
      () =>
        new Response(JSON.stringify(detail({ revision: 4 })), { status: 200 }),
    );
    const edit = { title: "Autumn" };

    const saved = await updateAlbum(access, ID, 3, edit, "key-1");

    expect(saved.revision).toBe(4);
    const [path, init] = access.fetch.mock.calls[0] ?? [];
    expect(path).toBe(
      "/api/photos/v1/albums/00000000-0000-7000-8000-000000000001",
    );
    expect(init?.method).toBe("PATCH");
    expect(Object.fromEntries(new Headers(init?.headers))).toEqual({
      "content-type": "application/json",
      "if-match": '"3"',
      "idempotency-key": '"key-1"',
    });
    expect(init?.body).toBe('{"title":"Autumn"}');
  });

  it("patch_never_sends_the_any_revision_if_match", async () => {
    const access = api(
      () => new Response(JSON.stringify(detail()), { status: 200 }),
    );
    for (const revision of [0, 1, 17])
      await updateAlbum(access, ID, revision, { title: "A" }, "k");
    const sent = access.fetch.mock.calls.map(([, init]) =>
      new Headers(init?.headers).get("if-match"),
    );
    expect(sent).toEqual(['"0"', '"1"', '"17"']);
  });

  it("patch_passes_its_abort_signal_on", async () => {
    const access = api(
      () => new Response(JSON.stringify(detail()), { status: 200 }),
    );
    const controller = new AbortController();
    await updateAlbum(access, ID, 3, { title: "A" }, "k", controller.signal);
    expect(access.fetch.mock.calls[0]?.[1]?.signal).toBe(controller.signal);
  });

  it("a_refused_patch_is_the_problem", async () => {
    const access = api(
      () =>
        new Response(
          JSON.stringify({
            type: "urn:stube:problem:precondition-failed",
            title: "Stale",
            status: 412,
          }),
          {
            status: 412,
            headers: { "content-type": "application/problem+json" },
          },
        ),
    );
    await expect(
      updateAlbum(access, ID, 3, { title: "A" }, "k"),
    ).rejects.toMatchObject({
      status: 412,
    });
  });
});

describe("createEditKeyHolder", () => {
  const keys = () => {
    let n = 0;
    return createEditKeyHolder(() => `key-${String(++n)}`);
  };

  it("the_same_request_keeps_its_key_and_any_change_gets_a_new_one", () => {
    const holder = keys();
    const first = holder.keyFor(ID, 3, { title: "A" });
    expect(holder.keyFor(ID, 3, { title: "A" })).toBe(first);
    const second = holder.keyFor(ID, 4, { title: "A" });
    expect(second).not.toBe(first);
    const third = holder.keyFor(ID, 4, { title: "B" });
    expect(third).not.toBe(second);
    expect(
      holder.keyFor(ID.replace("0001", "0002"), 4, { title: "B" }),
    ).not.toBe(third);
  });

  it("reset_and_release_forget_the_held_key", () => {
    const holder = keys();
    const first = holder.keyFor(ID, 3, { title: "A" });
    holder.release("some-other-key");
    expect(holder.keyFor(ID, 3, { title: "A" })).toBe(first);
    holder.release(first);
    const second = holder.keyFor(ID, 3, { title: "A" });
    expect(second).not.toBe(first);
    holder.reset();
    expect(holder.keyFor(ID, 3, { title: "A" })).not.toBe(second);
  });
});

describe("editFailure", () => {
  it("a_412_is_stale_and_a_404_or_403_is_gone", () => {
    expect(
      editFailure(problem(412, "urn:stube:problem:precondition-failed")),
    ).toEqual({
      kind: "stale",
    });
    expect(editFailure(problem(404))).toEqual({ kind: "gone" });
    expect(editFailure(problem(403))).toEqual({ kind: "gone" });
  });

  it("a_400_names_its_fields", () => {
    expect(
      editFailure(
        problem(400, "urn:stube:problem:validation", [
          { pointer: "/title", detail: "1 to 200 characters" },
          { pointer: "/description", detail: "too long" },
        ]),
      ),
    ).toEqual({
      kind: "fields",
      errors: { title: "1 to 200 characters", description: "too long" },
    });
    expect(editFailure(problem(400))).toEqual({
      kind: "failed",
      message: "Failed",
      retry: false,
    });
  });

  it("an_answer_that_was_not_stored_may_retry_and_the_rest_may_not", () => {
    const retry = {
      kind: "failed",
      message: "The album couldn't be saved. Try again.",
      retry: true,
    };
    expect(editFailure(new TypeError("offline"))).toEqual(retry);
    expect(editFailure(problem(500))).toEqual(retry);
    expect(editFailure(problem(429))).toEqual(retry);
    expect(editFailure(problem(409, "urn:stube:problem:conflict"))).toEqual(
      retry,
    );
    // A 428 is a request the client never makes; it is a failure, and never a silent retry.
    expect(
      editFailure(
        problem(428, "urn:stube:problem:photos:precondition-required"),
      ),
    ).toEqual({
      kind: "failed",
      message: "Failed",
      retry: false,
    });
  });
});
