/**
 * Boot (design D16, "Session endpoint"): read the session, then the household's manifest. A 401
 * from either sends the browser to sign-in with the current deep link as the return target.
 */
import { ProblemError } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import type { paths } from "@stube/sdk/openapi";
import type { Manifest, Session } from "./types.ts";
import {
  clearWindowLayouts,
  type WindowLayoutStorage,
} from "../desktop/persist.ts";

export interface BootEnv {
  fetch(input: string, init?: RequestInit): Promise<Response>;
  readonly location: { readonly href: string; assign(url: string): void };
  /** Remembers the last sign-in redirect across it (session storage). */
  readonly storage: Pick<Storage, "getItem" | "setItem">;
  readonly windowStorage: WindowLayoutStorage;
  now(): number;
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

const SESSION = "/bff/session";

const REDIRECT_KEY = "stube-login-redirect";
/** A 401 this soon after sending the browser to sign-in means the cookie does not stick. */
const REDIRECT_LOOP_MS = 30_000;

/**
 * The return target the BFF accepts (design D16): a path under `/app`, or `/` with its query
 * (`/?open=…` and `/?notifications=…` from notification links, design D2).
 */
export function returnTarget(href: string): string {
  const url = new URL(href);
  const isApp = url.pathname === "/app" || url.pathname.startsWith("/app/");
  if (isApp || url.pathname === "/")
    return url.pathname + url.search + url.hash;
  return "/";
}

export const loginUrl = (href: string): string =>
  `/bff/login?return_to=${encodeURIComponent(returnTarget(href))}`;

async function readSession(env: BootEnv): Promise<Session | null> {
  const response = await env.fetch(SESSION, {
    credentials: "same-origin",
    headers: { accept: "application/json" },
  });
  if (response.status === 401) return null;
  if (!response.ok) throw new BootError(SESSION, response.status);
  return (await response.json()) as Session;
}

async function readManifest(env: BootEnv): Promise<Manifest | null> {
  try {
    const { data } = await createApiClient<paths>(env).GET(
      "/api/v1/ui/manifest",
    );
    return data;
  } catch (error) {
    if (!(error instanceof ProblemError)) throw error;
    if (error.status === 401) return null;
    throw new BootError("the manifest", error.status);
  }
}

/** The session and manifest, or null after redirecting to sign-in. */
export async function boot(env: BootEnv): Promise<Booted | null> {
  const session = await readSession(env);
  const manifest = session && (await readManifest(env));
  if (!session || !manifest) {
    clearWindowLayouts(env.windowStorage);
    const last = Number(env.storage.getItem(REDIRECT_KEY));
    if (env.now() - last < REDIRECT_LOOP_MS)
      throw new BootError(session ? "the manifest" : SESSION, 401);
    env.storage.setItem(REDIRECT_KEY, String(env.now()));
    env.location.assign(loginUrl(env.location.href));
    return null;
  }
  return { session, manifest };
}
