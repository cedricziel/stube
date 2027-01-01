/** REST calls of the system apps, through the window's `ctx.api.fetch` (design D21). */
import { type ApiAccess, type ModuleContext, ProblemError } from "@stube/sdk";
import { type ApiClient, createApiClient } from "@stube/sdk/client";
import type { components, paths } from "@stube/sdk/openapi";
import { onDestroy } from "svelte";
import { inPageLanguage } from "@stube/ui";
import { texts } from "./texts/index.ts";

export type Schemas = components["schemas"];

const problem = (title: string, response: Response): ProblemError =>
  new ProblemError({ type: "about:blank", title }, response);

/** The typed client; a failure is thrown as a `ProblemError` in the language of the page. */
export const apiClient = (api: Pick<ApiAccess, "fetch">): ApiClient<paths> =>
  createApiClient<paths>({
    async fetch(path, init) {
      const response = await api.fetch(path, init);
      if (response.ok) return response;
      const refused = await ProblemError.fromResponse(response);
      throw refused
        ? inPageLanguage(refused)
        : problem(texts().problems.answered(response.status), response);
    },
  });

export type Discovery = Schemas["Discovery"];

/** The server's discovery document; throws when it cannot be read. */
export async function readDiscovery(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<Discovery> {
  const { data } = await apiClient(api).GET("/.well-known/stube", { signal });
  return data;
}

/** The server's discovery document, or an empty one when it cannot be read. */
export async function discover(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<Partial<Discovery>> {
  try {
    return await readDiscovery(api, signal);
  } catch {
    return {};
  }
}

const isTimeout = (error: unknown): boolean =>
  error instanceof DOMException && error.name === "TimeoutError";

/** Any thrown value as a problem `ProblemView` can show. */
export function asProblem(error: unknown): ProblemError {
  if (error instanceof ProblemError) return error;
  return problem(
    error instanceof TypeError || isTimeout(error)
      ? texts().problems.unreachable
      : texts().problems.unknown,
    Response.error(),
  );
}

/**
 * What to say, in the reader's language, about a change that would leave a household without
 * an owner: the only refusal that names one. Undefined for any other problem.
 */
export const ownerNeeded = (problem: ProblemError): string | undefined =>
  problem.type === "urn:stube:problem:conflict" &&
  "household_id" in problem.extensions
    ? texts().problems.ownerNeeded
    : undefined;

/** What to tell the person about a problem: its detail, else its title. */
export const describe = (problem: ProblemError): string =>
  ownerNeeded(problem) ?? problem.detail ?? problem.title;

/**
 * What a form says about `problem` beside its fields: the errors none of `shown` (the JSON
 * pointers of the fields on screen) displays, or, without field errors, the problem itself.
 */
export function formMessage(
  problem: ProblemError | null,
  shown: readonly string[],
): string | null {
  if (!problem) return null;
  if (problem.errors.length === 0) return describe(problem);
  const left = problem.errors.filter((e) => !shown.includes(e.pointer));
  if (left.length === 0) return null;
  const details = left.map((e) => e.detail).filter(Boolean);
  return details.length > 0
    ? `${problem.title}: ${details.join(" ")}`
    : problem.title;
}

/** `describe` for any thrown value. */
export const explain = (error: unknown): string => describe(asProblem(error));

/** Copies `text` and says so, or says how to copy it by hand. */
export async function copyText(
  ctx: ModuleContext,
  text: string,
  what: { readonly copied: string; readonly failed: string },
): Promise<void> {
  try {
    await navigator.clipboard.writeText(text);
    ctx.toast(what.copied);
  } catch {
    ctx.toast(what.failed, { kind: "error" });
  }
}

/**
 * A signal that aborts when the window closes or the calling section is destroyed, as the
 * window may stay open with another section. Call it while the component initialises.
 */
export function sectionSignal(windowSignal: AbortSignal): AbortSignal {
  const closed = new AbortController();
  onDestroy(() => {
    closed.abort();
  });
  return AbortSignal.any([windowSignal, closed.signal]);
}

/**
 * `signal` for one request, which then also ends after two minutes: for a `locked` dialog. Who
 * takes longer to confirm a sign-in has to send it once more.
 */
export const bounded = (signal: AbortSignal): AbortSignal =>
  AbortSignal.any([signal, AbortSignal.timeout(120_000)]);

/** Resolves after `ms`, or rejects with the abort reason once `signal` aborts. */
export function pause(ms: number, signal: AbortSignal): Promise<void> {
  return new Promise<void>((resolve, reject) => {
    if (signal.aborted) {
      reject(signal.reason as Error);
      return;
    }
    const abort = () => {
      clearTimeout(timer);
      reject(signal.reason as Error);
    };
    const timer = setTimeout(() => {
      signal.removeEventListener("abort", abort);
      resolve();
    }, ms);
    signal.addEventListener("abort", abort, { once: true });
  });
}

/**
 * Whether the server answered `problem` and stored that answer under the request's
 * Idempotency-Key, so a retry needs a new key. An unanswered request, a server failure or a
 * request still running (409) keeps its key, so the retry is the same request.
 */
export const isStoredRefusal = (problem: ProblemError): boolean =>
  problem.status > 0 && problem.status < 500 && problem.status !== 409;

/** A new `Idempotency-Key`, quoted as the Structured Field string it is (RFC 9651 §3.3.3). */
export const newKey = (): string => `"${crypto.randomUUID()}"`;

/**
 * The `Idempotency-Key` of a create form: retrying the same body reuses it, so the server
 * answers once; a different body, or a final answer, starts a new request.
 */
export class RetryKey {
  #key = "";
  #body: string | null = null;

  /** The header's value to send with `body`. */
  for(body: unknown): string {
    const sent = JSON.stringify(body);
    if (sent !== this.#body) {
      this.#key = newKey();
      this.#body = sent;
    }
    return this.#key;
  }

  /** Call after success (no problem) or a failure; only a final answer ends the request. */
  settle(problem?: ProblemError): void {
    if (!problem || isStoredRefusal(problem)) this.#body = null;
  }
}
