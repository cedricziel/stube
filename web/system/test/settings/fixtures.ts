import { createTestContext, type TestContextOptions } from "@stube/sdk/testing";
import { mount } from "../../src/settings/index.ts";
import { json } from "../http.ts";

export { json, problem } from "../http.ts";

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
