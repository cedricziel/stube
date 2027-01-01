import type { ApiAccess } from "@stube/sdk";
import { createApiClient, type ApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";

/** The answers and requests of the API document. */
export type Schemas = components["schemas"];

export const clientOf = (api: ApiAccess): ApiClient<paths> =>
  createApiClient<paths>(api);
