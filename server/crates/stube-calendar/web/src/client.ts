import type { ModuleContext } from "@stube/sdk";
import { createApiClient, type ApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";

/** The answers and requests of the API document. */
export type Schemas = components["schemas"];

/** Sends with an end: the page may be locked until the whole answer is there. */
export function limited(ctx: ModuleContext, path: string, init?: RequestInit, wait = 30_000) {
  const late = new AbortController();
  setTimeout(() => {
    late.abort();
  }, wait);
  const signals = [ctx.signal, late.signal, ...(init?.signal ? [init.signal] : [])];
  return ctx.api.fetch(path, { ...init, signal: AbortSignal.any(signals) });
}

export const clientOf = (ctx: ModuleContext): ApiClient<paths> =>
  createApiClient<paths>({ fetch: (path, init) => limited(ctx, path, init) });

/** The header that names one change. */
export interface Key { "Idempotency-Key": string }

/** For the attempts of one change: a retry after a lost answer does it once. */
export const newKey = (): Key => ({ "Idempotency-Key": JSON.stringify(crypto.randomUUID()) });

/** The ID that a path takes: the UUID alone. */
export const local = (id: string) => id.slice(-36);
