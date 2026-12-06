import { createTestContext, type TestContextOptions } from "@stube/sdk/testing";
import { mount } from "../../src/admin/index.ts";

export { json, problem } from "../http.ts";

export const SELF = "stube:core:account:00000000-0000-7000-8000-000000000001";

export const members = {
  items: [
    {
      id: SELF,
      display_name: "Test User",
      username: "test",
      email: "test@example.test",
      role: "admin",
    },
    {
      id: "stube:core:account:00000000-0000-7000-8000-00000000000a",
      display_name: "Grace Hopper",
      username: "grace",
      email: "grace@example.test",
      role: "owner",
    },
    {
      id: "stube:core:account:00000000-0000-7000-8000-00000000000b",
      display_name: "Ada Lovelace",
      username: "ada",
      email: null,
      role: "member",
    },
  ],
  next_cursor: null,
};

/** Mounts Admin into a fresh element attached to the document, as an `admin` by default. */
export function openAdmin(options: TestContextOptions = {}) {
  const ctx = createTestContext({
    module: { id: "system:admin", version: "0.0.0" },
    ...options,
    session: { accountId: SELF, role: "admin", ...options.session },
  });
  const el = document.createElement("div");
  document.body.replaceChildren(el);
  const handle = mount(el, ctx);
  return { ctx, el, handle };
}
