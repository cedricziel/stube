import { ProblemError, type ModuleContext } from "@stube/sdk";
import { createApiClient, type ApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";
import { inPageLanguage } from "@stube/ui";

/** The answers and requests of the API document. */
export type Schemas = components["schemas"];

/** Sends with an end: the page may be locked until the whole answer is there. */
export function limited(
  ctx: ModuleContext,
  path: string,
  init?: RequestInit,
  wait = 30_000,
) {
  const late = new AbortController();
  setTimeout(() => {
    late.abort();
  }, wait);
  const signals = [
    ctx.signal,
    late.signal,
    ...(init?.signal ? [init.signal] : []),
  ];
  return ctx.api.fetch(path, { ...init, signal: AbortSignal.any(signals) });
}

const waits = new WeakMap<ProblemError, number>();

function waitOf(response: Response): number | undefined {
  const header = response.headers.get("Retry-After");
  if (!header) return undefined;
  const seconds = Number(header);
  if (Number.isFinite(seconds) && seconds > 0) return Math.ceil(seconds);
  const at = Date.parse(header);
  if (Number.isNaN(at)) return undefined;
  return Math.max(1, Math.ceil((at - Date.now()) / 1_000));
}

/** Why the server refused, in the language of the page. */
export const refusal = async (response: Response) => {
  const problem = inPageLanguage(
    (await ProblemError.fromResponse(response)) ??
      new ProblemError({}, response),
  );
  const wait = waitOf(response);
  if (wait !== undefined) waits.set(problem, wait);
  return problem;
};

/** The seconds that a problem's `Retry-After` header asks to wait, when it has one. */
export const retryAfter = (problem: ProblemError | undefined) =>
  problem ? waits.get(problem) : undefined;

/**
 * The typed operations of the server. `answered` hears of each answer before it is read, so
 * that a change counts as made also when nobody can read what it answers.
 */
export const clientOf = (
  ctx: ModuleContext,
  answered?: (response: Response) => void,
): ApiClient<paths> =>
  createApiClient<paths>({
    fetch: async (path, init) => {
      const response = await limited(ctx, path, init);
      answered?.(response);
      if (!response.ok) throw await refusal(response);
      return response;
    },
  });

/** The header that names one change. */
export interface Key {
  "Idempotency-Key": string;
}

/** For the attempts of one change: a retry after a lost answer does it once. */
export const newKey = (): Key => ({
  "Idempotency-Key": JSON.stringify(crypto.randomUUID()),
});

/** The ID that a path takes: the UUID alone. */
export const local = (id: string) => id.slice(-36);
