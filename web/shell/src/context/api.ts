/**
 * `ctx.api.fetch` in the shell (design D16, "Shell client behaviour"): same-origin requests with
 * the session cookie, the CSRF header and an `Idempotency-Key` on unsafe methods, network
 * retries with the same key, and re-authentication for step-up, admin and module scopes.
 */
import type { ApiAccess } from "@stube/sdk";
import { ProblemError } from "@stube/sdk";
import type { Reauth, ReauthPurpose } from "./reauth.ts";

export interface ApiEnv {
  origin: string;
  fetch(input: string, init?: RequestInit): Promise<Response>;
  csrfToken(): string;
  /** A fresh `Idempotency-Key` header value: a quoted `crypto.randomUUID()` in the browser. */
  newKey(): string;
  reauth: Reauth;
  /** Modules of the manifest, whose missing scopes the shell may ask for. */
  moduleIds(): readonly string[];
}

const SAFE = new Set(["GET", "HEAD", "OPTIONS"]);
const NETWORK_RETRIES = 2;
const isAdminPath = (path: string): boolean =>
  // eslint-disable-next-line stube/generated-client -- tells paths apart, requests nothing
  path.startsWith("/api/v1/admin/");

/** Same-origin absolute paths only: no scheme, no `//host`, no backslash tricks. */
const isLocalPath = (path: string): boolean =>
  path.startsWith("/") && !path.startsWith("//") && !path.includes("\\");

const isAbort = (error: unknown): boolean =>
  error instanceof DOMException && error.name === "AbortError";

/** The owner (`music`, `instance`) of the scope a 403 `insufficient_scope` challenge names. */
function missingScopeOwner(response: Response): string | undefined {
  const challenge = response.headers.get("www-authenticate") ?? "";
  if (!challenge.includes('error="insufficient_scope"')) return undefined;
  return /scope="([a-z][a-z0-9_-]*):/.exec(challenge)?.[1];
}

async function reauthPurpose(
  path: string,
  response: Response,
  moduleIds: readonly string[],
): Promise<[ReauthPurpose, string?] | null> {
  if (response.status === 401) {
    const problem = await ProblemError.fromResponse(response);
    // `step_up` renews the household sign-in; admin paths use the admin one.
    if (isAdminPath(path)) return ["admin"];
    return problem?.type === "urn:stube:problem:step-up-required"
      ? ["step_up"]
      : null;
  }
  if (response.status === 403) {
    const owner = missingScopeOwner(response);
    // The gateway picks the admin family by path; without one it uses the household's.
    if (owner === "instance" && isAdminPath(path)) return ["admin"];
    if (owner && moduleIds.includes(owner)) return ["scope", owner];
  }
  return null;
}

export function createApi(env: ApiEnv): ApiAccess {
  /**
   * The key now used for a caller's key whose stored answer is a refusal. A caller that repeats
   * its request after a lost reply sends its own key, and must reach the attempt that may have run.
   */
  const replaced = new Map<string, string>();

  async function send(path: string, init: RequestInit, method: string) {
    const unsafe = !SAFE.has(method);
    const headers = new Headers(init.headers);
    if (unsafe) {
      headers.set("X-Stube-CSRF", env.csrfToken());
      const key = headers.get("Idempotency-Key") ?? env.newKey();
      headers.set("Idempotency-Key", replaced.get(key) ?? key);
    }
    const request: RequestInit = {
      ...init,
      method,
      headers,
      credentials: "same-origin",
    };
    for (let attempt = 0; ; attempt++) {
      try {
        return await env.fetch(path, request);
      } catch (error) {
        // Only keyed requests are safe to repeat: the server runs them once. A stream body
        // was consumed by the first attempt and cannot be sent again.
        if (
          !unsafe ||
          isAbort(error) ||
          attempt >= NETWORK_RETRIES ||
          init.body instanceof ReadableStream
        )
          throw error;
      }
    }
  }

  return {
    mediaUrl(path) {
      if (!isLocalPath(path))
        throw new TypeError(
          `ctx.api.mediaUrl takes a same-origin path: ${path}`,
        );
      const base = new URL(env.origin);
      const url = new URL(path, base);
      if (url.origin !== base.origin)
        throw new TypeError(
          `ctx.api.mediaUrl takes a same-origin path: ${path}`,
        );
      return url.href;
    },
    async fetch(path, init = {}) {
      if (!isLocalPath(path))
        throw new TypeError(`ctx.api.fetch takes a same-origin path: ${path}`);
      const method = (init.method ?? "GET").toUpperCase();
      const response = await send(path, init, method);
      const purpose = await reauthPurpose(path, response, env.moduleIds());
      if (!purpose || !(await env.reauth(...purpose))) return response;
      // The refused attempt's response is stored under its key, so the retry gets a new one.
      const own = new Headers(init.headers).get("Idempotency-Key");
      if (own !== null) replaced.set(own, env.newKey());
      return send(path, init, method);
    },
  };
}
