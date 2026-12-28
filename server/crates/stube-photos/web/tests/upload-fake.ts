import type { ApiAccess } from "@stube/sdk";

export const ROOT = "stube:files:folder:root";
export const problem = (
  status: number,
  body: Readonly<Record<string, unknown>> = {},
): Response =>
  new Response(JSON.stringify({ title: "Refused", status, ...body }), {
    status,
    headers: { "content-type": "application/problem+json" },
  });

/** The household of `createTestContext`'s session. */
export const HOUSEHOLD =
  "stube:core:household:00000000-0000-7000-8000-000000000002";
export const folder = (name: string): string => `stube:files:folder:${name}`;

/** The home space as the destination check sees it: folders by name, and what has a grant. */
export function fakeHome(state: {
  readonly folders?: readonly string[];
  readonly files?: readonly string[];
  readonly shared?: readonly string[];
  readonly linked?: readonly string[];
  readonly refused?: boolean;
  readonly home?: boolean;
  /** The household the session answers for; the test context's by default. */
  readonly household?: string;
}) {
  const folders = new Set(state.folders);
  const sent: string[] = [];
  const created: string[] = [];
  const fetch = (path: string, init?: RequestInit): Promise<Response> => {
    const url = new URL(path, "http://test");
    sent.push(`${init?.method ?? "GET"} ${url.pathname}`);
    if (url.pathname === "/api/v1/me/households")
      return Promise.resolve(
        Response.json({
          items: [{ id: state.household ?? HOUSEHOLD, current: true }],
          next_cursor: null,
        }),
      );
    if (url.pathname === "/api/files/v1/spaces")
      return Promise.resolve(
        Response.json({
          items:
            state.home === false ? [] : [{ kind: "home", root: ROOT }],
        }),
      );
    if (url.pathname === "/api/files/v1/folders") {
      const { name } = JSON.parse(init?.body as string) as { name: string };
      const taken = state.files?.includes(name)
        ? `stube:files:file:${name}`
        : folders.has(name)
          ? folder(name)
          : null;
      if (taken)
        return Promise.resolve(
          problem(409, {
            type: "urn:stube:problem:files:name-conflict",
            existing: taken,
          }),
        );
      folders.add(name);
      created.push(name);
      return Promise.resolve(
        Response.json({ id: folder(name) }, { status: 201 }),
      );
    }
    if (state.refused)
      return Promise.resolve(
        problem(403, { type: "urn:stube:problem:forbidden" }),
      );
    const object = url.searchParams.get("object") ?? "";
    const granted = url.pathname.endsWith("share-links")
      ? state.linked
      : state.shared;
    return Promise.resolve(
      Response.json({
        items: granted?.includes(object) ? [{ object }] : [],
        next_cursor: null,
      }),
    );
  };
  return { api: { fetch } as ApiAccess, sent, created };
}
