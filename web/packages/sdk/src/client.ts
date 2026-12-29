/** The typed API client of a module (design D17): the document's paths over `ctx.api.fetch`. */
import type {
  FilterKeys,
  HttpMethod,
  IsOperationRequestBodyOptional,
  PathsWithMethod,
  RequestBodyJSON,
  RequiredKeysOf,
  ResponseObjectMap,
  SuccessResponse,
} from "openapi-typescript-helpers";
import type { ApiAccess } from "./contract.ts";
// By its public name: a module bundles this file but shares the shell's `ProblemError`.
import { ProblemError } from "@stube/sdk";

/** The operation behind a path and method, as `openapi-typescript` writes it. */
type Operation<
  Paths,
  Path extends keyof Paths,
  Method extends HttpMethod,
> = Extract<FilterKeys<Paths[Path], Method>, Record<string | number, unknown>>;

type ParamsOption<Found> = Found extends { parameters: infer Params }
  ? RequiredKeysOf<Params> extends never
    ? { readonly params?: Params }
    : { readonly params: Params }
  : object;

type Body<Found> = RequestBodyJSON<{
  requestBody: NonNullable<FilterKeys<Found, "requestBody">>;
}>;

type BodyOption<Found> = [Body<Found>] extends [never]
  ? { readonly body?: never }
  : IsOperationRequestBodyOptional<Found> extends true
    ? { readonly body?: Body<Found> }
    : { readonly body: Body<Found> };

/** What an operation leaves to its caller: caching, redirects and headers outside the document. */
type FetchInit = Pick<
  RequestInit,
  "cache" | "redirect" | "headers" | "keepalive"
>;

type Options<Found> = ParamsOption<Found> &
  BodyOption<Found> & {
    /** Usually `ctx.signal`, so a closed window stops its requests. */
    readonly signal?: AbortSignal;
    readonly init?: FetchInit;
    /** The title of a failure that the server does not explain. */
    readonly failure?: string;
  };

/** A successful answer; every other one is thrown as a `ProblemError`. */
export interface ApiAnswer<Data> {
  /** Undefined for an operation that answers no body (204). */
  readonly data: [Data] extends [never] ? undefined : Data;
  readonly response: Response;
}

/** The JSON a success answers, `application/activity+json` and the like included. */
type Answer<Found extends Record<string | number, unknown>> = SuccessResponse<
  ResponseObjectMap<Found>,
  `${string}/json` | `${string}/${string}+json`
>;

type Call<Paths extends object, Method extends HttpMethod> = <
  Path extends PathsWithMethod<Paths, Method>,
>(
  path: Path,
  ...options: RequiredKeysOf<
    Options<Operation<Paths, Path, Method>>
  > extends never
    ? [options?: Options<Operation<Paths, Path, Method>>]
    : [options: Options<Operation<Paths, Path, Method>>]
) => Promise<ApiAnswer<Answer<Operation<Paths, Path, Method>>>>;

/** One method per HTTP method, taking a path of the document as it is written there. */
export interface ApiClient<Paths extends object> {
  readonly GET: Call<Paths, "get">;
  readonly PUT: Call<Paths, "put">;
  readonly POST: Call<Paths, "post">;
  readonly DELETE: Call<Paths, "delete">;
  readonly PATCH: Call<Paths, "patch">;
}

type Value = string | number | boolean | null | undefined;
type Values = Readonly<Record<string, Value | readonly Value[]>>;

/** The options of any operation, as the client reads them. */
interface AnyOptions {
  readonly params?: {
    readonly path?: Values;
    readonly query?: Values;
    readonly header?: Values;
  };
  readonly body?: unknown;
  readonly signal?: AbortSignal;
  readonly init?: FetchInit;
  readonly failure?: string;
}

function urlOf(template: string, params: AnyOptions["params"]): string {
  const path = template.replaceAll(/\{(\w+)\}/g, (_, name: string) => {
    const value = String(params?.path?.[name]);
    // Never escaped, and the browser folds them: the request would reach another route.
    if (value === "." || value === "..")
      throw new TypeError(
        `"${value}" is no value for {${name}} of ${template}`,
      );
    // A path may hold a colon as it is, and every global ID has some.
    return encodeURIComponent(value).replaceAll("%3A", ":");
  });
  const query = new URLSearchParams();
  for (const [name, value] of Object.entries(params?.query ?? {}))
    for (const item of [value].flat())
      if (item !== undefined && item !== null) query.append(name, String(item));
  return query.size > 0 ? `${path}?${query.toString()}` : path;
}

/**
 * A client of `Paths` (`paths` of `@stube/sdk/openapi`) for operations that speak JSON. It sends
 * through `api.fetch`, so the host adds credentials, CSRF and idempotency headers.
 */
export function createApiClient<Paths extends object>(
  api: Pick<ApiAccess, "fetch">,
): ApiClient<Paths> {
  const call =
    (method: string) =>
    async (
      path: string,
      { params, body, signal, init: extra, failure }: AnyOptions = {},
    ) => {
      const headers = new Headers(extra?.headers);
      for (const [name, value] of Object.entries(params?.header ?? {}))
        if (value !== undefined) headers.set(name, String(value));
      const init: RequestInit = { ...extra, method, headers };
      if (signal) init.signal = signal;
      if (body !== undefined) {
        headers.set("Content-Type", "application/json");
        init.body = JSON.stringify(body);
      }
      const response = await api.fetch(urlOf(path, params), init);
      if (!response.ok)
        throw (
          (await ProblemError.fromResponse(response, failure)) ??
          new ProblemError({ title: failure }, response)
        );
      const text = await response.text();
      return {
        data: text ? (JSON.parse(text) as unknown) : undefined,
        response,
      };
    };
  return {
    GET: call("GET"),
    PUT: call("PUT"),
    POST: call("POST"),
    DELETE: call("DELETE"),
    PATCH: call("PATCH"),
  } as unknown as ApiClient<Paths>;
}
