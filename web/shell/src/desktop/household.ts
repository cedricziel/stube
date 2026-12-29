import type { ApiClient } from "@stube/sdk/client";
import type { paths } from "@stube/sdk/openapi";

/**
 * Whether the session still answers for `household`, the one the page was loaded in. Ask after
 * reading, so that a switch in another tab between the two is seen.
 */
export async function stillIn(
  client: ApiClient<paths>,
  household: string,
  signal: AbortSignal,
): Promise<boolean> {
  const { data } = await client.GET("/api/v1/me/households", { signal });
  return data.items.find((item) => item.current)?.id === household;
}
