import { ProblemError, type ModuleContext } from "@stube/sdk";
import { createApiClient, type ApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";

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

export const clientOf = (ctx: ModuleContext): ApiClient<paths> =>
  createApiClient<paths>(ctx.api);

export function problemFrom(error: unknown, fallback: string): ProblemError {
  if (error instanceof ProblemError) return error;
  const detail = error instanceof Error ? error.message : undefined;
  return new ProblemError(
    { title: fallback, ...(detail === undefined ? {} : { detail }) },
    new Response(null, { status: 500 }),
  );
}

export const isDenied = (problem: ProblemError) =>
  [401, 403, 404].includes(problem.status);
