import type { ModuleContext } from "@stube/sdk";
import { call } from "../api.ts";

/** Whether the account administers the instance; false when that cannot be read. */
export async function isInstanceAdmin(ctx: ModuleContext): Promise<boolean> {
  try {
    const { data } = await call<{ readonly instance_admin: boolean }>(
      ctx.api,
      "GET",
      "/me",
      { signal: ctx.signal },
    );
    return data.instance_admin;
  } catch {
    return false;
  }
}
