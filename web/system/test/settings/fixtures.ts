import { createTestContext, type TestContextOptions } from "@stube/sdk/testing";
import {
  type AccountAccess,
  type AppearanceAccess,
  mount,
} from "../../src/settings/index.ts";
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
  language: null,
  password_sign_in: false,
};

/** Mounts Settings into a fresh element attached to the document. */
export function openSettings(
  options: TestContextOptions & {
    appearance?: AppearanceAccess;
    account?: AccountAccess;
    appNames?: Readonly<Record<string, string>>;
  } = {},
) {
  const ctx = createTestContext({
    module: { id: "system:settings", version: "0.0.0" },
    ...options,
    api: { "GET /api/v1/me": json(me, 200, { etag: '"v1"' }), ...options.api },
  });
  if (options.appearance)
    Object.assign(ctx, { appearance: options.appearance });
  if (options.account) Object.assign(ctx, { account: options.account });
  if (options.appNames) Object.assign(ctx, { appNames: options.appNames });
  const el = document.createElement("div");
  document.body.replaceChildren(el);
  const handle = mount(el, ctx);
  return { ctx, el, handle };
}

export const home = {
  id: "stube:core:household:00000000-0000-7000-8000-000000000002",
  name: "Lovelace",
  role: "member",
  current: true,
};
export const club = {
  id: "stube:core:household:00000000-0000-7000-8000-000000000003",
  name: "Chess club",
  role: "owner",
  current: false,
};
/** The caller's own membership, as it appears in the path. */
