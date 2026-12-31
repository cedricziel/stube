import { ProblemError, type ModuleContext } from "@stube/sdk";
import { createApiClient, type ApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";
import { inPageLanguage } from "@stube/ui";

export type Schemas = components["schemas"];
export type Table = Schemas["HouseholdTable"];
export type Field = Schemas["TableField"];
export type FieldKind = Schemas["TableFieldKind"];
export type Row = Schemas["TableRow"];
export type Cell = Schemas["TableCell"];
export type Member = Schemas["HouseholdMember"];
export type TableMember = Schemas["TableMember"];
export type TableGrantRole = Schemas["TableGrantRole"];
export type HouseholdApp = Schemas["HouseholdApp"];
export type PublicationState =
  | { kind: "unknown" }
  | { kind: "failed" }
  | { kind: "ready"; app: HouseholdApp | null };
export type RowDone =
  { kind: "saved"; row: Row } | { kind: "deleted"; id: string };

export interface Key {
  "Idempotency-Key": string;
}

export const newKey = (): Key => ({
  "Idempotency-Key": JSON.stringify(crypto.randomUUID()),
});

export const local = (id: string) => id.slice(-36);

export const ifMatch = (revision: number) => JSON.stringify(String(revision));

/** Why the server refused, in the language of the window. */
export const refusal = async (response: Response): Promise<ProblemError> =>
  inPageLanguage(
    (await ProblemError.fromResponse(response)) ??
      new ProblemError({}, response),
  );

export const clientOf = (ctx: ModuleContext): ApiClient<paths> =>
  createApiClient<paths>({
    fetch: async (path, init) => {
      const response = await ctx.api.fetch(path, init);
      if (!response.ok) throw await refusal(response);
      return response;
    },
  });

export function problemFrom(error: unknown, fallback: string): ProblemError {
  if (error instanceof ProblemError) return error;
  // What the browser says about a lost connection helps nobody, and is in its own language.
  return new ProblemError(
    { title: fallback },
    new Response(null, { status: 500 }),
  );
}

export const isDenied = (problem: ProblemError) =>
  [401, 403, 404].includes(problem.status);
