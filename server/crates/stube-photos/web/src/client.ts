import { ProblemError, type ApiAccess } from "@stube/sdk";
import { createApiClient, type ApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";
import { inPageLanguage } from "@stube/ui";
import { translated } from "./texts/index.ts";

/** The answers and requests of the API document. */
export type Schemas = components["schemas"];

/** A client of the API, whose refusals come in the language of the page. */
export const clientOf = (api: ApiAccess): ApiClient<paths> =>
  createApiClient<paths>({
    fetch: async (path, init) => {
      const response = await api.fetch(path, init);
      // An English page leaves every answer to the client as it is.
      if (!response.ok && translated()) {
        const refusal = await ProblemError.fromResponse(response);
        // A refusal without a title stays with the client, which names the request.
        if (refusal?.title.trim()) throw inPageLanguage(refusal);
        // The status line is English, and a browser would show it where nothing else is said.
        return new Response(response.body, {
          status: response.status,
          headers: response.headers,
        });
      }
      return response;
    },
  });

/** A retry with the same key is the same request, so a lost answer never does a thing twice. */
export const idempotent = (key: string): { "Idempotency-Key": string } => ({
  "Idempotency-Key": `"${key}"`,
});
