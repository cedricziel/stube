/**
 * The `ModuleContext` a window's `mount` receives (design D3): the module's shared services plus
 * this window's handle and route. Listeners a module registers end with the mount's signal.
 */
import type {
  BaseContext,
  ModuleContext,
  Playing,
  ProgressState,
  Route,
  Unsubscribe,
  WindowHandle,
} from "@stube/sdk";
import { CONTRACT_VERSION, toModulePath } from "@stube/sdk";
import type { Windows } from "./windows.ts";

/** What every window and background surface of one module shares. */
export type ModuleServices = Omit<
  BaseContext,
  "contractVersion" | "module" | "basePath" | "signal" | "progress"
> & {
  /** `ctx.progress` for the module that reports; the context supplies its id. */
  progress(module: string, taskId: string, state: ProgressState | null): void;
};

export interface ContextOptions {
  readonly windows: Windows;
  readonly windowId: string;
  readonly services: ModuleServices;
  /** Aborted by the loader after `unmount`. */
  readonly signal: AbortSignal;
}

/** `url` when this server serves it, else nothing: no module makes the shell ask another one. */
function ownAddress(url: string | null): string | null {
  if (url === null || !URL.canParse(url, location.href)) return null;
  const { href } = new URL(url, location.href);
  return href.startsWith(`${location.origin}/`) ? href : null;
}

export function createModuleContext({
  windows,
  windowId,
  services,
  signal,
}: ContextOptions): ModuleContext {
  const entry = windows.get(windowId);
  if (!entry) throw new Error(`no window ${windowId}`);
  const { module } = entry;

  /** Registers until `stop` or the end of the mount, whichever comes first. */
  const scoped = (register: () => Unsubscribe): Unsubscribe => {
    if (signal.aborted) return () => undefined;
    const stop = register();
    signal.addEventListener("abort", stop, { once: true });
    return () => {
      stop();
      signal.removeEventListener("abort", stop);
    };
  };

  const route = (): Route => {
    const current = windows.get(windowId)?.route ?? `/${module.id}`;
    const url = new URL(current, "http://module.invalid");
    return {
      path: toModulePath(module.id, url.pathname) ?? "/",
      query: url.searchParams,
    };
  };

  let playing: Playing | null = null;
  signal.addEventListener("abort", () => {
    windows.endPlaying(playing);
  });

  const handle: WindowHandle = {
    id: windowId,
    get presentation() {
      return windows.compact ? "fullscreen" : "window";
    },
    get focused() {
      return windows.handleState(windowId).focused;
    },
    get state() {
      return windows.handleState(windowId).state;
    },
    setTitle: (title) => {
      windows.setTitle(windowId, title);
    },
    setBadge: (count) => {
      windows.setBadge(windowId, count);
    },
    setPlaying: (sound) => {
      if (signal.aborted) return;
      if (sound) windows.setPlaying(windowId, sound, ownAddress(sound.cover));
      else windows.endPlaying(playing);
      playing = sound;
    },
    focus: () => {
      windows.focus(windowId);
    },
    close: () => void windows.close(windowId),
    onStateChange: (cb) =>
      scoped(() =>
        windows.onState(windowId, () => {
          cb(handle);
        }),
      ),
    onBeforeClose: (cb) => scoped(() => windows.guard(windowId, cb)),
  };

  return {
    ...services,
    // Spreading copied the session once; it changes after a re-authentication.
    get session() {
      return services.session;
    },
    progress: (taskId, state) => {
      services.progress(module.id, taskId, state);
    },
    contractVersion: CONTRACT_VERSION,
    module: { id: module.id, version: module.version },
    basePath: `/app/${module.id}`,
    signal,
    window: handle,
    get route() {
      return route();
    },
    intent: entry.intent,
    onRouteChange: (cb) =>
      scoped(() =>
        windows.onRoute(windowId, () => {
          cb(route());
        }),
      ),
    navigate: (path, opts) => {
      windows.navigate(windowId, path, opts?.replace);
    },
  };
}
