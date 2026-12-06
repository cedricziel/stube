import { createTestContext, type TestContextOptions } from "@stube/sdk/testing";
import { mount } from "../../src/settings/index.ts";

export const ACCOUNT =
  "stube:core:account:00000000-0000-7000-8000-000000000001";

export const me = {
  id: ACCOUNT,
  username: "ada",
  display_name: "Ada Lovelace",
  email: "ada@example.test",
  email_verified: true,
  instance_admin: false,
};

export const json = (
  body: unknown,
  status = 200,
  headers: Record<string, string> = {},
) =>
  new Response(body === undefined ? null : JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", ...headers },
  });

export const problem = (
  status: number,
  type: string,
  title: string,
  extra: Record<string, unknown> = {},
) =>
  new Response(JSON.stringify({ type, title, status, ...extra }), {
    status,
    headers: { "content-type": "application/problem+json" },
  });

/** Mounts Settings into a fresh element attached to the document. */
export function openSettings(options: TestContextOptions = {}) {
  const ctx = createTestContext({
    module: { id: "system:settings", version: "0.0.0" },
    ...options,
    api: { "GET /api/v1/me": json(me, 200, { etag: '"v1"' }), ...options.api },
  });
  const el = document.createElement("div");
  document.body.replaceChildren(el);
  const handle = mount(el, ctx);
  return { ctx, el, handle };
}
