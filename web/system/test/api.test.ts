import { ProblemError } from "@stube/sdk";
import { createTestContext } from "@stube/sdk/testing";
import { describe, expect, it } from "vitest";
import { apiClient, asProblem } from "../src/api.ts";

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
    const { data, response } = await apiClient(ctx.api).GET("/api/v1/me");
    expect(data).toEqual({ username: "ada" });
    expect(response.headers.get("ETag")).toBe('"v1"');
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
    const reply = await apiClient(ctx.api).PATCH("/api/v1/me", {
      params: { header: { "If-Match": '"v1"', "Idempotency-Key": '"k1"' } },
      body: { display_name: "Ada" },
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
    const error = await apiClient(ctx.api)
      .GET("/api/v1/household/members")
      .catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ProblemError);
    expect((error as ProblemError).type).toBe("urn:stube:problem:forbidden");
  });

  it("non_problem_failure_becomes_problem_with_status", async () => {
    const ctx = createTestContext({
      api: { "GET /api/v1/me": new Response("oops", { status: 502 }) },
    });
    const error = await apiClient(ctx.api)
      .GET("/api/v1/me")
      .catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ProblemError);
    expect((error as ProblemError).status).toBe(502);
  });

  it("network_error_becomes_problem", () => {
    const p = asProblem(new TypeError("Failed to fetch"));
    expect(p.title).toBe("Stube could not be reached");
  });

  it("passes_the_abort_signal", async () => {
    let seen: AbortSignal | null | undefined;
    const signal = new AbortController().signal;
    await apiClient({
      fetch: (_, init) => {
        seen = init?.signal;
        return Promise.resolve(new Response(null, { status: 204 }));
      },
    }).DELETE("/api/v1/me/sessions/{id}", {
      params: { path: { id: "s1" } },
      signal,
    });
    expect(seen).toBe(signal);
  });
});
