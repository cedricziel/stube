import { ProblemError, type ModuleContext } from "@stube/sdk";
import { createApiClient, type ApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";
import { inPageLanguage, unanswered } from "@stube/ui";

export type Schemas = components["schemas"];
export type Table = Schemas["HouseholdTable"];
export type Field = Schemas["TableField"];
export type Row = Schemas["TableRow"];
export type Cell = Schemas["TableCell"];
export type TaskList = Schemas["TaskList"];
export type Rule =
  paths["/api/workflows/v1/rules"]["get"]["responses"][200]["content"]["application/json"]["items"][number];
export type Run =
  paths["/api/workflows/v1/rules/{id}/runs"]["get"]["responses"][200]["content"]["application/json"]["items"][number];
export type RuleInput =
  paths["/api/workflows/v1/rules"]["post"]["requestBody"]["content"]["application/json"];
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
  return new ProblemError(
    { title: fallback },
    new Response(null, { status: 500 }),
  );
}
export const isDenied = (problem: ProblemError) =>
  [401, 403, 404].includes(problem.status);
export const isConflict = (problem: ProblemError) =>
  problem.status === 409 || problem.type === "urn:stube:problem:conflict";

/** The definition a rule holds, or nothing while its source or list is unavailable. */
export function definitionOf(rule: Rule): RuleInput | undefined {
  if (!rule.available) return;
  const {
    collection_id,
    row_id,
    stock_field_id,
    minimum_field_id,
    list_id,
    label,
  } = rule;
  if (
    !collection_id ||
    !row_id ||
    !stock_field_id ||
    !minimum_field_id ||
    !list_id ||
    !label
  )
    return;
  return {
    collection_id,
    row_id,
    stock_field_id,
    minimum_field_id,
    list_id,
    label,
  };
}

export interface DisableRequest {
  key: Key;
  ruleId: string;
  revision: number;
  started: number;
}
export type DisableResult =
  | { kind: "ok"; rule: Rule }
  | { kind: "late" }
  | { kind: "unanswered" }
  | { kind: "conflict" }
  | { kind: "denied"; problem: ProblemError }
  | { kind: "failed"; problem: ProblemError };
export async function sendDisable(
  client: ApiClient<paths>,
  pending: DisableRequest,
  signal: AbortSignal,
  fallback: string,
): Promise<DisableResult> {
  try {
    const { data } = await client.POST("/api/workflows/v1/rules/{id}/disable", {
      params: {
        path: { id: local(pending.ruleId) },
        header: { ...pending.key, "If-Match": ifMatch(pending.revision) },
      },
      signal,
    });
    return signal.aborted ? { kind: "late" } : { kind: "ok", rule: data };
  } catch (error) {
    if (signal.aborted) return { kind: "late" };
    const next = problemFrom(error, fallback);
    if (isConflict(next)) return { kind: "conflict" };
    if (unanswered(error)) return { kind: "unanswered" };
    return {
      kind: isDenied(next) ? "denied" : "failed",
      problem: next,
    };
  }
}
export interface RetryRequest {
  key: Key;
  runId: string;
  started: number;
}
export type RetryResult =
  | { kind: "ok"; run: Run }
  | { kind: "late" }
  | { kind: "unanswered" }
  | { kind: "conflict" }
  | { kind: "denied"; problem: ProblemError }
  | { kind: "failed"; problem: ProblemError };
export async function sendRetry(
  client: ApiClient<paths>,
  pending: RetryRequest,
  signal: AbortSignal,
  fallback: string,
): Promise<RetryResult> {
  const answer = await settle(
    client.POST("/api/workflows/v1/runs/{id}/retry", {
      params: { path: { id: local(pending.runId) }, header: pending.key },
      signal,
    }),
    fallback,
  );
  if (signal.aborted) return { kind: "late" };
  if (answer.ok) return { kind: "ok", run: answer.value.data };
  const next = answer.problem;
  if (isConflict(next)) return { kind: "conflict" };
  if (unanswered(next)) return { kind: "unanswered" };
  return { kind: isDenied(next) ? "denied" : "failed", problem: next };
}
export type Settled<T> =
  { ok: true; value: T } | { ok: false; problem: ProblemError };

export async function settle<T>(
  work: Promise<T>,
  fallback: string,
): Promise<Settled<T>> {
  try {
    return { ok: true, value: await work };
  } catch (error) {
    return { ok: false, problem: problemFrom(error, fallback) };
  }
}

/** Every list the member can use, page by page. */
export async function allLists(
  client: ApiClient<paths>,
  signal: AbortSignal,
): Promise<TaskList[]> {
  const items: TaskList[] = [];
  let cursor: string | undefined;
  for (;;) {
    const { data } = await client.GET("/api/tasks/v1/lists", {
      params: { query: { limit: 50, ...(cursor ? { cursor } : {}) } },
      signal,
    });
    items.push(...data.items);
    if (data.next_cursor === null) return items;
    cursor = data.next_cursor;
  }
}

export async function readChoices(
  client: ApiClient<paths>,
  signal: AbortSignal,
  fallback: string,
) {
  const [tables, lists] = await Promise.all([
    settle(
      client
        .GET("/api/tables/v1/tables", { signal })
        .then((answer) => answer.data.items),
      fallback,
    ),
    settle(allLists(client, signal), fallback),
  ]);
  return { tables, lists };
}
