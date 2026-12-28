import { createTestContext, type TestContextOptions } from "@stube/sdk/testing";
import { mount } from "../../src/admin/index.ts";

export { json, problem } from "../http.ts";

export const SELF = "stube:core:account:00000000-0000-7000-8000-000000000001";

export const members = {
  items: [
    {
      id: SELF,
      kind: "person",
      display_name: "Test User",
      username: "test",
      email: "test@example.test",
      role: "admin",
    },
    {
      id: "stube:core:account:00000000-0000-7000-8000-00000000000a",
      kind: "person",
      display_name: "Grace Hopper",
      username: "grace",
      email: "grace@example.test",
      role: "owner",
    },
    {
      id: "stube:core:account:00000000-0000-7000-8000-00000000000b",
      kind: "person",
      display_name: "Ada Lovelace",
      username: "ada",
      email: null,
      role: "member",
    },
  ],
  next_cursor: null,
};

/** `GET /api/v1/storage/quotas`: one row per member, with one member lacking a quota row. */
export const quotas = {
  items: [
    {
      account_id: SELF,
      limit_bytes: null,
      used_bytes: 3_500_000_000,
      reserved_bytes: 0,
    },
    {
      account_id: "stube:core:account:00000000-0000-7000-8000-00000000000a",
      limit_bytes: 1_000_000_000_000,
      used_bytes: 250_000_000_000,
      reserved_bytes: 0,
    },
    {
      account_id: "stube:core:account:00000000-0000-7000-8000-00000000000b",
      limit_bytes: 50_000_000_000,
      used_bytes: 12_000_000_000,
      reserved_bytes: 500_000_000,
    },
  ],
};

/** `GET /api/v1/storage/usage`: the caller's account and the household totals. */
export const usage = {
  account: {
    used_bytes: 3_500_000_000,
    reserved_bytes: 0,
    limit_bytes: null,
  },
  household: {
    used_bytes: 300_000_000_000,
    reserved_bytes: 5_000_000_000,
    limit_bytes: 1_000_000_000_000,
  },
};

/** The storage section's API responses. */
export const storage = {
  "GET /api/v1/storage/quotas": quotas,
  "GET /api/v1/household/members": members,
  "GET /api/v1/storage/usage": usage,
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
