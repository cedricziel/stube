/**
 * `@stube/sdk/testing`: a fake `ModuleContext` that records what a module asks of its host, so
 * module UIs unit-test `mount` without a shell (design D17).
 */
import type {
  ModuleContext,
  ObjectRef,
  ProgressState,
  Route,
  SaveResult,
  SaveTextRequest,
  SessionInfo,
  ToastOptions,
  Unsubscribe,
  WindowHandle,
} from "./contract.ts";
import { CONTRACT_VERSION } from "./index.ts";

/** A fixture response: a `Response`, a function producing one, or a JSON body served with 200. */
export type ApiFixture = unknown;

export interface TestContextOptions {
  readonly module?: { readonly id: string; readonly version: string };
  /** Module-relative path, default `/`. */
  readonly route?: string;
  readonly intent?: ModuleContext["intent"];
  readonly session?: Partial<SessionInfo>;
  /** Fixtures by `"<METHOD> <path>"`; unmatched requests answer 404 with a problem. */
  readonly api?: Readonly<Record<string, ApiFixture>>;
  readonly pointerDrag?: boolean;
  /** Gives `ctx.objects.save` this behaviour; without it the member is absent, as on the web desktop. */
  readonly save?: (id: string | ObjectRef) => Promise<SaveResult>;
  /** Gives `ctx.objects.saveText` this behaviour; without it the member is absent. */
  readonly saveText?: (request: SaveTextRequest) => Promise<SaveResult>;
  /** Gives `ctx.api.streamUrl` this behaviour; without it the member is absent, as on the web desktop. */
  readonly streamUrl?: (path: string) => string | undefined;
}

/** Every call the module made, in order. */
export interface TestCalls {
  readonly window: [string, ...unknown[]][];
  readonly navigate: { path: string; replace: boolean }[];
  readonly toast: { message: string; opts: ToastOptions | undefined }[];
  readonly dnd: [string, ...unknown[]][];
  readonly progress: { taskId: string; state: ProgressState | null }[];
  readonly openModule: { moduleId: string; path: string | undefined }[];
  readonly objects: (string | ObjectRef)[];
  /** Every `ctx.objects.save` request. */
  readonly saves: (string | ObjectRef)[];
  /** Every `ctx.objects.saveText` request. */
  readonly saveTexts: SaveTextRequest[];
  readonly background: [string, ...unknown[]][];
  /** `"<METHOD> <path>"` of every API request. */
  readonly api: string[];
}

export interface TestContext extends ModuleContext {
  readonly calls: TestCalls;
}

const ORIGIN = "http://stube.test";

const toRoute = (path: string): Route => {
  const url = new URL(path, ORIGIN);
  return { path: url.pathname, query: url.searchParams };
};

const json = (body: unknown, status: number, type: string): Response =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": type },
  });

export function createTestContext(
  options: TestContextOptions = {},
): TestContext {
  const module = options.module ?? { id: "test", version: "0.0.0" };
  const calls: TestCalls = {
    window: [],
    navigate: [],
    toast: [],
    dnd: [],
    progress: [],
    openModule: [],
    objects: [],
    saves: [],
    saveTexts: [],
    background: [],
    api: [],
  };
  const { save, saveText, streamUrl } = options;
  const abort = new AbortController();
  const routeListeners = new Set<(route: Route) => void>();
  const closeGuards = new Set<() => boolean | Promise<boolean>>();
  const listen = <T>(set: Set<T>, cb: T): Unsubscribe => {
    set.add(cb);
    return () => set.delete(cb);
  };
  let route = toRoute(options.route ?? "/");
  let closing = false;
  const running = new Set<string>();

  const window: WindowHandle = {
    id: "w_00000000-0000-7000-8000-000000000000",
    presentation: "window",
    focused: true,
    state: "normal",
    setTitle: (title) => calls.window.push(["setTitle", title]),
    setBadge: (count) => calls.window.push(["setBadge", count]),
    setPlaying: (playing) => calls.window.push(["setPlaying", playing]),
    focus: () => calls.window.push(["focus"]),
    close: () => {
      if (closing || abort.signal.aborted) return;
      closing = true;
      void (async () => {
        try {
          for (const guard of closeGuards) if (!(await guard())) return;
          calls.window.push(["close"]);
          abort.abort();
        } catch (error) {
          // A throwing guard keeps the window open, as in the shell.
          calls.window.push(["closeGuardFailed", error]);
        } finally {
          closing = false;
        }
      })();
    },
    onStateChange: () => () => undefined,
    onBeforeClose: (cb) => listen(closeGuards, cb),
  };

  return {
    calls,
    contractVersion: CONTRACT_VERSION,
    module,
    basePath: `/app/${module.id}`,
    session: {
      kind: "user",
      householdId: "stube:core:household:00000000-0000-7000-8000-000000000002",
      ...(options.session?.kind === "link"
        ? { accountId: null, role: "viewer", displayName: "" }
        : {
            accountId:
              "stube:core:account:00000000-0000-7000-8000-000000000001",
            role: "member",
            displayName: "Test User",
          }),
      locale: "en",
      timeZone: "UTC",
      scopes: [],
      ...options.session,
    },
    api: {
      ...(streamUrl ? { streamUrl } : {}),
      mediaUrl: (path) => {
        if (
          !path.startsWith("/") ||
          path.startsWith("//") ||
          path.includes("\\")
        )
          throw new TypeError(
            `ctx.api.mediaUrl takes a same-origin path: ${path}`,
          );
        const url = new URL(path, ORIGIN);
        if (url.origin !== ORIGIN)
          throw new TypeError(
            `ctx.api.mediaUrl takes a same-origin path: ${path}`,
          );
        return url.href;
      },
      fetch: async (path, init) => {
        const url = new URL(path, ORIGIN);
        const request = new Request(url, init);
        const key = `${request.method.toUpperCase()} ${url.pathname}${url.search}`;
        calls.api.push(key);
        const fixture = options.api?.[key];
        if (fixture === undefined)
          return json(
            {
              type: "urn:stube:problem:not-found",
              title: "Not found",
              status: 404,
              detail: `no fixture for ${key}`,
            },
            404,
            "application/problem+json",
          );
        if (fixture instanceof Response) return fixture.clone();
        if (typeof fixture === "function")
          return (fixture as (r: Request) => Response | Promise<Response>)(
            request,
          );
        return json(fixture, 200, "application/json");
      },
    },
    theme: {
      scheme: "light",
      contrast: "normal",
      reducedMotion: false,
      onChange: () => () => undefined,
    },
    events: { subscribe: () => () => undefined },
    objects: {
      open: (idOrRef) => {
        calls.objects.push(idOrRef);
        return Promise.resolve();
      },
      resolve: () => Promise.resolve([]),
      ...(save
        ? {
            save: (idOrRef: string | ObjectRef) => {
              calls.saves.push(idOrRef);
              return save(idOrRef);
            },
          }
        : {}),
      ...(saveText
        ? {
            saveText: (request: SaveTextRequest) => {
              calls.saveTexts.push(request);
              return saveText(request);
            },
          }
        : {}),
    },
    dnd: {
      pointerDrag: options.pointerDrag ?? true,
      draggable: (_, __, opts) => {
        calls.dnd.push(["draggable", opts.label]);
        return () => undefined;
      },
      dropTarget: (_, opts) => {
        calls.dnd.push(["dropTarget", opts.label]);
        return () => undefined;
      },
      offer: (items) => calls.dnd.push(["offer", items]),
    },
    background: {
      start: (surfaceId, input) => {
        calls.background.push(["start", surfaceId, input]);
        running.add(surfaceId);
        return Promise.resolve();
      },
      stop: (surfaceId) => {
        calls.background.push(["stop", surfaceId]);
        running.delete(surfaceId);
      },
      running: (surfaceId) => running.has(surfaceId),
    },
    progress: (taskId, progressState) =>
      calls.progress.push({ taskId, state: progressState }),
    toast: (message, opts) => calls.toast.push({ message, opts }),
    openModule: (moduleId, path) => {
      calls.openModule.push({ moduleId, path });
      return Promise.resolve();
    },
    signal: abort.signal,
    window,
    get route() {
      return route;
    },
    onRouteChange: (cb) => listen(routeListeners, cb),
    navigate: (path, opts) => {
      calls.navigate.push({ path, replace: opts?.replace ?? false });
      route = toRoute(path);
      for (const cb of routeListeners) cb(route);
    },
    intent: options.intent ?? null,
  };
}

export {
  assertHostBehavior,
  assertHostConformance,
  checkHostBehavior,
  checkHostConformance,
  type HostProbes,
} from "./conformance.ts";
