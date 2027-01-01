/**
 * The `ModuleContext` of a view link (design D27): every member, with what a guest has no
 * part in answering as a host without it. Requests carry the link's token and no cookie.
 */
import {
  CONTRACT_VERSION,
  type ModuleContext,
  type ObjectRef,
  type Route,
  type ThemeState,
  type Unsubscribe,
} from "@stube/sdk";
import type { Progress } from "../context/progress.ts";
import type { Toasts } from "../context/toasts.ts";
import { uuidv7 } from "../context/uuid.ts";
import type { LinkSession } from "./redeem.ts";
import { linkSave } from "./save.ts";

export interface LinkHost {
  readonly link: LinkSession;
  fetch: typeof fetch;
  readonly origin: string;
  /** Where the views a guest moved through are kept, so that Back works. */
  readonly history: Pick<History, "state" | "pushState" | "replaceState">;
  /** Fires `popstate`. */
  readonly events: EventTarget;
  readonly theme: ThemeState;
  readonly toasts: Toasts;
  readonly progress: Progress;
  /** `shared` when it is the title of the shared object itself, not of something in it. */
  setTitle(title: string, shared: boolean): void;
  /** Whether the shared object itself turned out to be gone, each time it is asked for. */
  setMissing(missing: boolean): void;
  close(): void;
  /** Addresses the page's media worker answers; absent where there is none. */
  readonly streamUrl?: ((path: string) => string | undefined) | undefined;
  readonly locale: string;
  readonly timeZone: string;
}

const none: Unsubscribe = () => undefined;

const refuse = (): Promise<never> =>
  Promise.reject(new Error("a shared link shows its own content only"));

/** The reference for a global id, `stube:<module>:<type>:<uuid>`. */
function refOf(id: string): ObjectRef {
  const [, module = "", type = ""] = id.split(":");
  return { id, type: `${module}/${type}` };
}

/** The scopes the token names; empty when it cannot be read. */
function scopesOf(token: string): string[] {
  try {
    const claims = atob(
      (token.split(".")[1] ?? "").replaceAll("-", "+").replaceAll("_", "/"),
    );
    const { scope } = JSON.parse(claims) as { scope?: unknown };
    return typeof scope === "string" ? scope.split(" ") : [];
  } catch {
    return [];
  }
}

export function createLinkContext(
  host: LinkHost,
  module: { readonly id: string; readonly version: string },
  signal: AbortSignal,
): ModuleContext {
  const { link, history } = host;
  const origin = new URL(host.origin);
  const local = (path: string): URL => {
    const url = new URL(path, origin);
    if (!path.startsWith("/") || url.origin !== origin.origin)
      throw new TypeError(`not a same-origin path: ${path}`);
    return url;
  };

  let intent: ModuleContext["intent"] = {
    kind: "open",
    objects: [refOf(link.grant.object)],
  };
  // The route lives in the history entry, never in the address: that stays `/s/`.
  const held = (): string =>
    (history.state as { route?: string } | null)?.route ?? "/";
  const route = (): Route => {
    const url = new URL(held(), "http://module.invalid");
    return { path: url.pathname, query: url.searchParams };
  };
  const listeners = new Set<(route: Route) => void>();
  const changed = (): void => {
    for (const listener of listeners) listener(route());
  };
  host.events.addEventListener("popstate", changed, { signal });

  const session = {
    kind: "link",
    accountId: null,
    householdId: "",
    role: link.grant.role,
    displayName: "",
    locale: host.locale,
    timeZone: host.timeZone,
    scopes: scopesOf(link.grant.access_token),
  } as const;

  const api: ModuleContext["api"] = {
    mediaUrl: (path) => local(path).href,
    ...(host.streamUrl ? { streamUrl: host.streamUrl } : {}),
    async fetch(path, init = {}) {
      const { pathname } = local(path);
      const headers = new Headers(init.headers);
      headers.set("authorization", `Bearer ${await link.token()}`);
      const answer = await host.fetch(path, {
        ...init,
        headers,
        credentials: "omit",
        redirect: "error",
        referrerPolicy: "no-referrer",
      });
      if (answer.status === 401) await link.refused();
      // The last 36 characters are the id, when the path names the shared object itself.
      if (link.grant.object.endsWith(pathname.slice(-36)))
        host.setMissing(answer.status === 404);
      return answer;
    },
  };
  // Only Files has downloads a link's browser can start itself.
  const save =
    module.id === "files"
      ? linkSave(
          { fetch: (path, init) => api.fetch(path, { ...init, signal }) },
          () => link.token(),
        )
      : undefined;

  return {
    contractVersion: CONTRACT_VERSION,
    module,
    basePath: "/s",
    signal,
    session,
    theme: host.theme,
    api,
    events: { subscribe: () => none },
    objects: {
      open(target) {
        const ref = typeof target === "string" ? refOf(target) : target;
        if (!ref.id.startsWith(`stube:${module.id}:`)) return refuse();
        intent = { kind: "open", objects: [ref] };
        changed();
        return Promise.resolve();
      },
      resolve: () => Promise.resolve([]),
      ...(save
        ? {
            save: (target: string | ObjectRef) =>
              save(typeof target === "string" ? target : target.id),
            folderArchives: true,
          }
        : {}),
    },
    dnd: {
      pointerDrag: false,
      draggable: () => none,
      dropTarget: () => none,
      offer: () => undefined,
    },
    background: {
      start: () => refuse(),
      stop: () => undefined,
      running: () => false,
    },
    progress: (taskId, state) => {
      host.progress.report(module.id, taskId, state);
    },
    toast: (message, opts) => {
      host.toasts.show(message, opts);
    },
    openModule: () => refuse(),
    window: {
      id: `w_${uuidv7()}`,
      presentation: "fullscreen",
      focused: true,
      state: "maximized",
      setTitle: (title) => {
        host.setTitle(
          title,
          held() === "/" && intent?.objects?.[0]?.id === link.grant.object,
        );
      },
      setBadge: () => undefined,
      focus: () => undefined,
      close: () => {
        host.close();
      },
      onStateChange: () => none,
      onBeforeClose: () => none,
    },
    get route() {
      return route();
    },
    get intent() {
      return intent;
    },
    onRouteChange(cb) {
      listeners.add(cb);
      const stop = () => void listeners.delete(cb);
      signal.addEventListener("abort", stop, { once: true });
      return stop;
    },
    navigate(path, opts) {
      const state = { route: path };
      // No URL: the address bar keeps `/s/` and learns nothing.
      if (opts?.replace) history.replaceState(state, "");
      else history.pushState(state, "");
      changed();
    },
  };
}
