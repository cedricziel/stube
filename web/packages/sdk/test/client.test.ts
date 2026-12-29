import type { paths } from "@stube/sdk/openapi";
import { type ApiAccess, ProblemError } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import { describe, expect, it } from "vitest";

const RULE = {
  provider_id: "p1",
  match_kind: "domain",
  value: "",
  role: "member",
};

interface Sent {
  readonly path: string;
  readonly init: RequestInit;
}

/** A client whose host answers every request with `answer`, and what the host was asked. */
function clientOf(answer: () => Response) {
  const sent: Sent[] = [];
  const api: ApiAccess = {
    fetch(path, init = {}) {
      sent.push({ path, init });
      return Promise.resolve(answer());
    },
    mediaUrl: (path) => path,
  };
  return { client: createApiClient<paths>(api), sent };
}

const problem = (status: number, body: object) => () =>
  new Response(JSON.stringify({ status, ...body }), {
    status,
    headers: { "Content-Type": "application/problem+json" },
  });

const caught = (promise: Promise<unknown>) =>
  promise.then(
    () => undefined,
    (error: unknown) => error,
  );

describe("createApiClient", () => {
  it.each([".", ".."])("refuses_%s_as_a_path_value", async (id) => {
    const { client, sent } = clientOf(
      () => new Response(null, { status: 204 }),
    );
    const error = await caught(
      client.DELETE("/api/v1/household/join-rules/{id}", {
        params: { path: { id } },
      }),
    );
    expect(error).toBeInstanceOf(TypeError);
    expect(sent).toEqual([]);
  });

  it("keeps_a_global_id_readable_in_a_path", async () => {
    const { client, sent } = clientOf(
      () => new Response(null, { status: 204 }),
    );
    await client.DELETE("/api/v1/household/join-rules/{id}", {
      params: { path: { id: "stube:core:rule:1" } },
    });
    expect(sent.map((request) => request.path)).toEqual([
      "/api/v1/household/join-rules/stube:core:rule:1",
    ]);
  });

  it("passes_what_the_caller_sets_for_fetch", async () => {
    const { client, sent } = clientOf(() => Response.json({ items: [] }));
    await client.GET("/api/v1/activity", {
      init: {
        cache: "no-store",
        redirect: "error",
        headers: { "If-None-Match": '"1"' },
      },
    });
    const init = sent[0]?.init;
    expect(init).toMatchObject({ cache: "no-store", redirect: "error" });
    expect(new Headers(init?.headers).get("If-None-Match")).toBe('"1"');
  });

  it("names_only_a_failure_the_server_does_not_explain", async () => {
    const failure = "The activity could not be loaded";
    const plain = clientOf(() => new Response("Bad gateway", { status: 502 }));
    expect(
      await caught(plain.client.GET("/api/v1/activity", { failure })),
    ).toMatchObject({ title: failure, status: 502 });
    const explained = clientOf(problem(403, { title: "Not yours" }));
    expect(
      await caught(explained.client.GET("/api/v1/activity", { failure })),
    ).toMatchObject({ title: "Not yours", status: 403 });
    const untitled = clientOf(problem(409, { title: " ", current: 4 }));
    expect(
      await caught(untitled.client.GET("/api/v1/activity", { failure })),
    ).toMatchObject({ title: failure, extensions: { current: 4 } });
  });

  it("validation_problem_becomes_problem_error_with_pointer", async () => {
    const { client } = clientOf(
      problem(422, {
        type: "urn:stube:problem:validation",
        title: "Invalid",
        errors: [{ pointer: "/value", detail: "is empty" }],
      }),
    );
    const error = await caught(
      client.POST("/api/v1/household/join-rules", { body: RULE }),
    );
    expect(error).toBeInstanceOf(ProblemError);
    expect(error).toMatchObject({
      type: "urn:stube:problem:validation",
      status: 422,
      errors: [{ pointer: "/value", detail: "is empty" }],
    });
  });

  it("forbidden_throws_without_parsing_data", async () => {
    let read = false;
    const { client } = clientOf(() => {
      const response = new Response("<html>", { status: 403 });
      response.json = () => {
        read = true;
        return Promise.reject(new Error("read as data"));
      };
      return response;
    });
    const error = await caught(client.GET("/api/v1/me/households"));
    expect(error).toBeInstanceOf(ProblemError);
    expect(error).toMatchObject({ type: "about:blank", status: 403 });
    expect(read).toBe(false);
  });

  it("sends_a_relative_path_and_a_repeatable_body_through_the_host", async () => {
    const { client, sent } = clientOf(() => Response.json({}));
    const { signal } = new AbortController();
    await client.POST("/api/v1/household/join-rules", { body: RULE, signal });
    expect(sent).toHaveLength(1);
    expect(sent[0]?.path).toBe("/api/v1/household/join-rules");
    expect(sent[0]?.init).toMatchObject({
      method: "POST",
      body: JSON.stringify(RULE),
      signal,
    });
    expect(new Headers(sent[0]?.init.headers).get("Content-Type")).toBe(
      "application/json",
    );
  });

  it("escapes_path_and_query_parameters", async () => {
    const { client, sent } = clientOf(() => Response.json({ items: [] }));
    await client.DELETE("/api/v1/household/join-rules/{id}", {
      params: { path: { id: "a/b?c" } },
    });
    await client.GET("/api/v1/activity", {
      params: { query: { object: "x y&z" } },
    });
    expect(sent.map(({ path }) => path)).toEqual([
      "/api/v1/household/join-rules/a%2Fb%3Fc",
      "/api/v1/activity?object=x+y%26z",
    ]);
  });

  it("answers_the_data_and_the_response", async () => {
    const { client } = clientOf(() =>
      Response.json(
        { items: [], next_cursor: null },
        { headers: { ETag: '"7"' } },
      ),
    );
    const { data, response } = await client.GET("/api/v1/me/households");
    expect(data).toEqual({ items: [], next_cursor: null });
    expect(response.headers.get("ETag")).toBe('"7"');
  });

  it("a_failed_request_keeps_its_error", async () => {
    const failure = new TypeError("Failed to fetch");
    const client = createApiClient<paths>({
      fetch: () => Promise.reject(failure),
      mediaUrl: (path) => path,
    });
    expect(await caught(client.GET("/api/v1/me/households"))).toBe(failure);
  });
});
