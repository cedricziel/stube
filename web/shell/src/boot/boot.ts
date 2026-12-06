/**
 * Boot (design D16, "Session endpoint"): read the session, then the household's manifest. A 401
 * from either sends the browser to sign-in with the current deep link as the return target.
 */
import type { Manifest, Session } from "./types.ts";

export interface BootEnv {
  fetch(input: string, init?: RequestInit): Promise<Response>;
  readonly location: { readonly href: string; assign(url: string): void };
}

export interface Booted {
  readonly session: Session;
  readonly manifest: Manifest;
}

/** Boot failed for a reason other than a missing session; the shell shows it. */
export class BootError extends Error {
  readonly path: string;
  readonly status: number;
  constructor(path: string, status: number) {
    super(`${path} answered ${String(status)}`);
    this.name = "BootError";
    this.path = path;
    this.status = status;
  }
}

const SIGNED_OUT = Symbol("signed-out");

/** The return target the BFF accepts: `/` or a path under `/app` (design D16). */
export function returnTarget(href: string): string {
  const url = new URL(href);
  const isApp = url.pathname === "/app" || url.pathname.startsWith("/app/");
  return isApp ? url.pathname + url.search + url.hash : "/";
}

export const loginUrl = (href: string): string =>
  `/bff/login?return_to=${encodeURIComponent(returnTarget(href))}`;

async function getJson<T>(
  env: BootEnv,
  path: string,
): Promise<T | typeof SIGNED_OUT> {
  const response = await env.fetch(path, {
    credentials: "same-origin",
    headers: { accept: "application/json" },
  });
  if (response.status === 401) return SIGNED_OUT;
  if (!response.ok) throw new BootError(path, response.status);
  return (await response.json()) as T;
}

/** The session and manifest, or null after redirecting to sign-in. */
export async function boot(env: BootEnv): Promise<Booted | null> {
  const session = await getJson<Session>(env, "/bff/session");
  const manifest =
    session === SIGNED_OUT
      ? SIGNED_OUT
      : await getJson<Manifest>(env, "/api/v1/ui/manifest");
  if (session === SIGNED_OUT || manifest === SIGNED_OUT) {
    env.location.assign(loginUrl(env.location.href));
    return null;
  }
  return { session, manifest };
}
