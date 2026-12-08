import { ProblemError } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { describe, expect, it } from "vitest";
import { asProblem, call, listAll } from "../src/api.ts";

const problem = (status: number, type: string, title: string) =>
  new Response(JSON.stringify({ type, title, status }), {
    status,
    headers: { "content-type": "application/problem+json" },
  });

describe("api", () => {
  it("returns_json_and_etag", async () => {
    const ctx = createTestContext({
      api: {
        "GET /api/v1/me": new Response('{"username":"ada"}', {
          headers: { "content-type": "application/json", etag: '"v1"' },
        }),
      },
    });
    const reply = await call<{ username: string }>(ctx.api, "GET", "/me");
    expect(reply).toEqual({ data: { username: "ada" }, etag: '"v1"' });
  });

  it("sends_json_body_and_headers", async () => {
    let seen: Request | undefined;
    const ctx = createTestContext({
      api: {
        "PATCH /api/v1/me": (request: Request) => {
          seen = request;
          return new Response(null, { status: 204 });
        },
      },
    });
    const reply = await call(ctx.api, "PATCH", "/me", {
      body: { display_name: "Ada" },
      headers: { "If-Match": '"v1"' },
      idempotencyKey: "k1",
    });
    expect(reply.data).toBeUndefined();
    expect(seen?.headers.get("content-type")).toBe("application/json");
    expect(seen?.headers.get("If-Match")).toBe('"v1"');
    expect(seen?.headers.get("Idempotency-Key")).toBe('"k1"');
    expect(await seen?.json()).toEqual({ display_name: "Ada" });
  });

  it("throws_problem_error", async () => {
    const ctx = createTestContext({
      api: {
        "GET /api/v1/household/members": problem(
          403,
          "urn:stube:problem:forbidden",
          "You may not do that",
        ),
      },
    });
    const error = await call(ctx.api, "GET", "/household/members").catch(
      (e: unknown) => e,
    );
    expect(error).toBeInstanceOf(ProblemError);
    expect((error as ProblemError).type).toBe("urn:stube:problem:forbidden");
  });

  it("non_problem_failure_becomes_problem_with_status", async () => {
    const ctx = createTestContext({
      api: { "GET /api/v1/me": new Response("oops", { status: 502 }) },
    });
    const error = await call(ctx.api, "GET", "/me").catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ProblemError);
    expect((error as ProblemError).status).toBe(502);
  });

  it("network_error_becomes_problem", () => {
    const p = asProblem(new TypeError("Failed to fetch"));
    expect(p.title).toBe("Stube could not be reached");
  });

  it("list_all_follows_next_cursor", async () => {
    const ctx = createTestContext({
      api: {
        "GET /api/v1/me/sessions": { items: [1, 2], next_cursor: "c2" },
        "GET /api/v1/me/sessions?cursor=c2": { items: [3], next_cursor: null },
      },
    });
    expect(await listAll<number>(ctx.api, "/me/sessions")).toEqual([1, 2, 3]);
  });

  it("list_all_stops_on_a_repeated_cursor", async () => {
    const ctx = createTestContext({
      api: {
        "GET /api/v1/me/sessions": { items: [1], next_cursor: "c2" },
        "GET /api/v1/me/sessions?cursor=c2": { items: [2], next_cursor: "c2" },
      },
    });
    await expect(listAll(ctx.api, "/me/sessions")).rejects.toThrow(
      "repeated cursor",
    );
  });

  it("passes_the_abort_signal", async () => {
    let seen: AbortSignal | null | undefined;
    const signal = new AbortController().signal;
    await call(
      {
        mediaUrl: (path) => `https://stube.test${path}`,
        fetch: (_, init) => {
          seen = init?.signal;
          return Promise.resolve(new Response(null, { status: 204 }));
        },
      },
      "DELETE",
      "/me/sessions/s1",
      { signal },
    );
    expect(seen).toBe(signal);
  });
});
