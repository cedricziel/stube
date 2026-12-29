import type { ModuleContext } from "@stube/sdk";
import { apiClient } from "../api.ts";

/** Whether the account administers the instance; false when that cannot be read. */
export async function isInstanceAdmin(ctx: ModuleContext): Promise<boolean> {
  try {
    const { data } = await apiClient(ctx.api).GET("/api/v1/me", {
      signal: ctx.signal,
    });
    return data.instance_admin;
  } catch {
    return false;
  }
}
