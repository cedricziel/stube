/**
 * REST calls of the system apps, through the window's `ctx.api.fetch` (design D21). Hand-typed
 * per section until the generated client (group 5) covers these endpoints.
 */
import { type ApiAccess, type ModuleContext, ProblemError } from "@stube/sdk";
import { onDestroy } from "svelte";
import { texts } from "./texts/index.ts";

export interface CallOptions {
  /** Sent as JSON. */
  readonly body?: unknown;
  readonly headers?: Readonly<Record<string, string>>;
  /** Reused on a retry the person asks for, so the server answers it once. */
  readonly idempotencyKey?: string;
  /** Usually `ctx.signal`, so a closed window stops its requests. */
  readonly signal?: AbortSignal;
}

export interface Reply<T> {
  /** Undefined for an empty body (204). */
  readonly data: T;
  readonly etag: string | null;
}

const CORE = "urn:stube:problem:";

/** A problem from the server in the language of the page. */
function inPageLanguage(problem: ProblemError): ProblemError {
  const { server } = texts().problems;
  if (!server) return problem;
  const { type, title, detail, status, instance, errors, extensions } = problem;
  const known = type.startsWith(CORE)
    ? server.known[type.slice(CORE.length)]
    : undefined;
  return new ProblemError(
    {
      ...extensions,
      type,
      status,
      instance,
      title: known?.title ?? server.failed(title),
      detail: known?.detail ?? (detail && server.says(detail)),
      errors: errors.map((e) => ({
        ...e,
        detail: e.detail && server.says(e.detail),
      })),
    },
    Response.error(),
  );
}

const problem = (title: string, response: Response): ProblemError =>
  new ProblemError({ type: "about:blank", title }, response);

/** `value` as a Structured Field string (RFC 9651 §3.3.3), the form `Idempotency-Key` takes. */
const sfString = (value: string): string =>
  `"${value.replaceAll("\\", "\\\\").replaceAll('"', '\\"')}"`;

/** Sends `method` to `/api/v1<path>`; throws a `ProblemError` for every failure answer. */
export async function call<T = undefined>(
  api: ApiAccess,
  method: string,
  path: string,
  options: CallOptions = {},
): Promise<Reply<T>> {
  const headers = new Headers(options.headers);
  if (options.idempotencyKey !== undefined)
    headers.set("Idempotency-Key", sfString(options.idempotencyKey));
  const init: RequestInit = { method, headers };
  if (options.signal) init.signal = options.signal;
  if (options.body !== undefined) {
    headers.set("Content-Type", "application/json");
    init.body = JSON.stringify(options.body);
  }
  const response = await api.fetch(`/api/v1${path}`, init);
  if (!response.ok) {
    const refused = await ProblemError.fromResponse(response);
    throw refused
      ? inPageLanguage(refused)
      : problem(texts().problems.answered(response.status), response);
  }
  const text = await response.text();
  return {
    data: (text ? JSON.parse(text) : undefined) as T,
    etag: response.headers.get("ETag"),
  };
}

/** The parts of `/.well-known/stube` the system apps read. */
export interface Discovery {
  readonly public_url?: string;
  readonly modules?: readonly {
    readonly id: string;
    readonly protocols: readonly string[];
  }[];
  /** Not served yet (search group); an older server offers no languages. */
  readonly search?: { readonly languages?: readonly string[] };
}

/** The server's discovery document; throws when it cannot be read. */
export async function readDiscovery(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<Discovery> {
  const response = await api.fetch("/.well-known/stube", { signal });
  if (!response.ok)
    throw problem(texts().problems.answered(response.status), response);
  return (await response.json()) as Discovery;
}

/** The server's discovery document, or an empty one when it cannot be read. */
export async function discover(
  api: ApiAccess,
  signal: AbortSignal,
): Promise<Discovery> {
  try {
    return await readDiscovery(api, signal);
  } catch {
    return {};
  }
}

interface Page<T> {
  readonly items: readonly T[];
  /** Absent on lists the server does not page. */
  readonly next_cursor?: string | null;
}

/** Every item of a list (`{items, next_cursor}`), following cursors when it is paged. */
export async function listAll<T>(
  api: ApiAccess,
  path: string,
  signal?: AbortSignal,
): Promise<T[]> {
  const items: T[] = [];
  const seen = new Set<string>();
  let cursor: string | null = null;
  do {
    if (cursor !== null) {
      if (seen.has(cursor)) throw new Error(`${path}: repeated cursor`);
      seen.add(cursor);
    }
    const sep = path.includes("?") ? "&" : "?";
    const url: string =
      cursor === null
        ? path
        : `${path}${sep}cursor=${encodeURIComponent(cursor)}`;
    const { data }: Reply<Page<T>> = await call<Page<T>>(
      api,
      "GET",
      url,
      signal ? { signal } : {},
    );
    items.push(...data.items);
    cursor = data.next_cursor ?? null;
  } while (cursor !== null);
  return items;
}

/** Any thrown value as a problem `ProblemView` can show. */
export function asProblem(error: unknown): ProblemError {
  if (error instanceof ProblemError) return error;
  return problem(
    error instanceof TypeError
      ? texts().problems.unreachable
      : texts().problems.unknown,
    Response.error(),
  );
}

/** What to tell the person about a problem: its detail, else its title. */
export const describe = (problem: ProblemError): string =>
  problem.detail ?? problem.title;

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

/**
 * The `Idempotency-Key` of a create form: retrying the same body reuses it, so the server
 * answers once; a different body, or a final answer, starts a new request.
 */
export class RetryKey {
  #key = "";
  #body: string | null = null;

  /** The key to send with `body`. */
  for(body: unknown): string {
    const sent = JSON.stringify(body);
    if (sent !== this.#body) {
      this.#key = crypto.randomUUID();
      this.#body = sent;
    }
    return this.#key;
  }

  /** Call after success (no problem) or a failure; only a final answer ends the request. */
  settle(problem?: ProblemError): void {
    if (!problem || isStoredRefusal(problem)) this.#body = null;
  }
}

/**
 * `POST /api/v1/exports` and `GET /api/v1/exports/{id}`: the statuses of core-foundation's
 * `core.exports`. `download` is the archive's URL, present once the export is complete.
 */
export interface Export {
  readonly id: string;
  readonly status: "pending" | "running" | "complete" | "failed";
  readonly download?: string;
}
