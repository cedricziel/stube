/** Window layout is tab-scoped; dock and appearance preferences remain account-persistent. */
import type { ApiAccess } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import type { paths } from "@stube/sdk/openapi";
import type { ManifestModule } from "../boot/types.ts";
import { size, type Windows } from "../context/windows.ts";
import { defaultPinned } from "../dock/dock.ts";
import * as wm from "../wm/index.ts";
import { appearanceOf } from "./appearance.ts";

export const SAVE_DELAY_MS = 2000;
/** A desktop that has not arrived by then is treated as unreadable. */
export const LOAD_TIMEOUT_MS = 5000;

type StoredZone = Exclude<wm.SnapZone, "maximised"> | "maximized";

const ZONES: readonly StoredZone[] = [
  "left",
  "right",
  "top-left",
  "top-right",
  "bottom-left",
  "bottom-right",
  "maximized",
];

export interface StoredWindow {
  readonly id: string;
  /** A module id, or `system:<app>`. */
  readonly app: string;
  /** Module-qualified route with its query. */
  readonly route: string;
  /** The window's geometry when it is neither snapped nor maximised. */
  readonly x: number;
  readonly y: number;
  readonly w: number;
  readonly h: number;
  readonly state: "normal" | "minimized";
  /** Where the window is snapped or maximised, also while it is minimised. */
  readonly snap: StoredZone | null;
}

export interface DesktopState {
  readonly v: 1;
  /** In the order they opened. */
  readonly windows: readonly StoredWindow[];
  /** Window ids, most recently used first. */
  readonly order: readonly string[];
  readonly focused: string | null;
  readonly dock: {
    readonly pinned: readonly string[];
    readonly position: wm.DockPosition;
  };
  readonly preferences: {
    readonly theme: string;
    readonly contrast: string;
    readonly motion: string;
  };
}

export interface WindowLayoutStorage {
  readonly length: number;
  getItem(key: string): string | null;
  key(index: number): string | null;
  removeItem(key: string): void;
  setItem(key: string, value: string): void;
}

export interface WindowLayoutSession {
  readonly storage: WindowLayoutStorage;
  readonly accountId: string;
  readonly householdId: string;
}

export interface DesktopLoadOptions {
  readonly session?: WindowLayoutSession;
  readonly timeoutMs?: number;
}

export const WINDOW_LAYOUT_KEY_PREFIX = "stube-window-layout:v1:";

export function windowLayoutKey(session: WindowLayoutSession): string {
  return `${WINDOW_LAYOUT_KEY_PREFIX}${session.accountId}:${session.householdId}`;
}

/** Clears every tab-scoped layout when the browser session ends. */
export function clearWindowLayouts(storage: WindowLayoutStorage): void {
  for (let at = storage.length - 1; at >= 0; at--) {
    const key = storage.key(at);
    if (key?.startsWith(WINDOW_LAYOUT_KEY_PREFIX)) storage.removeItem(key);
  }
}

/** What the shell uses when no state could be read: the server's default (design D8). */
export const defaultState = (
  modules: readonly ManifestModule[],
): DesktopState => ({
  v: 1,
  windows: [],
  order: [],
  focused: null,
  dock: { pinned: defaultPinned(modules), position: "bottom" },
  preferences: { theme: "system", contrast: "system", motion: "system" },
});

type Loose = Record<string, unknown>;

const isObject = (value: unknown): value is Loose =>
  typeof value === "object" && value !== null;

const strings = (value: unknown): string[] =>
  Array.isArray(value)
    ? value.filter((v): v is string => typeof v === "string")
    : [];

function storedWindow(value: unknown): StoredWindow | null {
  if (!isObject(value)) return null;
  const { id, app, route, x, y, w, h, state, snap } = value;
  const numbers = [x, y, w, h].every(
    (n) => typeof n === "number" && Number.isFinite(n),
  );
  if (
    typeof id !== "string" ||
    typeof app !== "string" ||
    typeof route !== "string" ||
    !numbers ||
    (state !== "normal" && state !== "minimized")
  )
    return null;
  return {
    id,
    app,
    route,
    x: x as number,
    y: y as number,
    w: w as number,
    h: h as number,
    state,
    snap: ZONES.find((zone) => zone === snap) ?? null,
  };
}

/** Keeps what the shell can use of a stored state; null when it is not a version 1 state. */
function parse(value: unknown): DesktopState | null {
  if (!isObject(value) || value["v"] !== 1) return null;
  const dock = isObject(value["dock"]) ? value["dock"] : {};
  const position = dock["position"];
  const preferences = isObject(value["preferences"])
    ? value["preferences"]
    : {};
  const choice = (key: string): string => {
    const v = preferences[key];
    return typeof v === "string" ? v : "system";
  };
  const focused = value["focused"];
  return {
    v: 1,
    windows: (Array.isArray(value["windows"]) ? value["windows"] : [])
      .map(storedWindow)
      .filter((w) => w !== null),
    order: strings(value["order"]),
    focused: typeof focused === "string" ? focused : null,
    dock: {
      pinned: strings(dock["pinned"]),
      position:
        position === "left" || position === "right" ? position : "bottom",
    },
    preferences: {
      theme: choice("theme"),
      contrast: choice("contrast"),
      motion: choice("motion"),
    },
  };
}

/** The stored state, or null when it cannot be read in time. */
export async function loadDesktop(
  api: ApiAccess,
  options: DesktopLoadOptions = {},
): Promise<DesktopState | null> {
  try {
    const { data } = await createApiClient<paths>(api).GET(
      "/api/v1/ui/desktop",
      { signal: AbortSignal.timeout(options.timeoutMs ?? LOAD_TIMEOUT_MS) },
    );
    const persistent = parse(data);
    if (!persistent) return null;
    const layout = options.session ? loadWindowLayout(options.session) : null;
    return {
      ...persistent,
      windows: layout?.windows ?? [],
      order: layout?.order ?? [],
      focused: layout?.focused ?? null,
    };
  } catch (error) {
    console.error(error);
    return null;
  }
}

/** Reads only the layout matching this tab's current account and household. */
export function loadWindowLayout(
  session: WindowLayoutSession,
): Pick<DesktopState, "windows" | "order" | "focused"> {
  const empty = { windows: [], order: [], focused: null } as const;
  try {
    const stored = session.storage.getItem(windowLayoutKey(session));
    if (!stored) return empty;
    const value: unknown = JSON.parse(stored);
    if (!isObject(value)) return empty;
    if (
      value["v"] !== 1 ||
      value["account"] !== session.accountId ||
      value["household"] !== session.householdId
    )
      return empty;
    const parsed = parse({ ...value, dock: {}, preferences: {} });
    if (!parsed) return empty;
    return {
      windows: parsed.windows,
      order: parsed.order,
      focused: parsed.focused,
    };
  } catch {
    return empty;
  }
}

/**
 * Opens the stored windows of apps that are still in the manifest, with their routes, stacking
 * order and geometry re-clamped to the current area (design D8). A single-window app keeps its
 * most recently used window. `modules` includes the system apps the shell can open.
 */
export function restoreDesktop(
  windows: Windows,
  state: DesktopState,
  modules: readonly ManifestModule[],
): void {
  const rank = (id: string): number => {
    const at = state.order.indexOf(id);
    return at < 0 ? state.order.length : at;
  };
  const byUse = state.windows
    .map((stored, opened) => ({ stored, opened }))
    .sort((a, b) => rank(a.stored.id) - rank(b.stored.id));
  const ids = new Set<string>();
  const single = new Set<string>();
  const kept: {
    stored: StoredWindow;
    module: ManifestModule;
    opened: number;
  }[] = [];
  for (const { stored, opened } of byUse) {
    const module = modules.find((m) => m.id === stored.app && m.bundle);
    if (!module || ids.has(stored.id) || single.has(module.id)) continue;
    if (kept.length === wm.MAX_WINDOWS) break;
    ids.add(stored.id);
    if (!module.bundle?.windows.multi) single.add(module.id);
    kept.push({ stored, module, opened });
  }
  windows.restore(
    kept.map(({ stored, module }) => toWindowState(stored, module)),
    kept
      .slice()
      .sort((a, b) => a.opened - b.opened)
      .map(({ stored, module }) => ({
        id: stored.id,
        module,
        route: stored.route,
      })),
  );
}

function toWindowState(
  stored: StoredWindow,
  module: ManifestModule,
): wm.WindowState {
  const rect = { x: stored.x, y: stored.y, width: stored.w, height: stored.h };
  const zone = stored.snap === "maximized" ? "maximised" : stored.snap;
  return {
    id: stored.id,
    app: module.id,
    rect,
    minSize: size(module.bundle?.windows.min_size ?? []) ?? wm.DEFAULT_MIN_SIZE,
    minimised: stored.state === "minimized",
    // `wm.setArea` fills the zone's rectangle from the area.
    ...(zone ? { snapped: { zone, restore: rect } } : {}),
  };
}

/** The current tab layout and `base`'s dock and appearance preferences. */
export function snapshot(windows: Windows, base: DesktopState): DesktopState {
  const desktop = windows.layoutDesktop;
  const states = new Map(desktop.windows.map((w) => [w.id, w]));
  const stored: StoredWindow[] = [];
  for (const entry of windows.entries()) {
    const w = states.get(entry.id);
    if (!w) continue;
    const rect = w.snapped?.restore ?? w.rect;
    const zone = w.snapped?.zone;
    stored.push({
      id: w.id,
      app: entry.module.id,
      route: entry.route,
      x: Math.round(rect.x),
      y: Math.round(rect.y),
      w: Math.round(rect.width),
      h: Math.round(rect.height),
      state: w.minimised ? "minimized" : "normal",
      snap: zone === "maximised" ? "maximized" : (zone ?? null),
    });
  }
  return {
    ...base,
    windows: stored,
    order: desktop.windows.map((w) => w.id),
    focused: wm.focused(desktop)?.id ?? null,
  };
}

export interface PersistenceOptions {
  readonly api: ApiAccess;
  readonly windows: Windows;
  /** The combined state after merging server preferences with this tab's layout. */
  readonly state: DesktopState;
  readonly document: {
    readonly visibilityState: DocumentVisibilityState;
    addEventListener(type: "visibilitychange", cb: () => void): void;
    removeEventListener(type: "visibilitychange", cb: () => void): void;
  };
  readonly session?: WindowLayoutSession;
  readonly savePreferences?: boolean;
}

/** Saves tab layout and account preferences 2 s after changes and on page hide. */
export class Persistence {
  readonly #options: PersistenceOptions;
  #state: DesktopState;
  /** The last save failed, so the server lacks a change that the next save must carry. */
  #failed = false;
  /** The layout the server has, or the one it is about to get. */
  #saved: string;
  #savedLayout: string;
  #area: wm.Size;
  readonly savesPreferences: boolean;
  #timer: ReturnType<typeof setTimeout> | undefined;
  /** Debounced saves run one at a time, so an older layout never lands after a newer one. */
  #running: Promise<void> = Promise.resolve();

  constructor(options: PersistenceOptions) {
    this.#options = options;
    this.#state = options.state;
    this.#saved = this.#body();
    this.#savedLayout = this.#layoutBody();
    this.#area = options.windows.desktop.area;
    this.savesPreferences = options.savePreferences ?? true;
  }

  /** Starts watching for changes; returns a function that stops it. */
  start(): () => void {
    const { windows, document } = this.#options;
    const unsubscribe = windows.subscribe(() => {
      const { area } = windows.desktop;
      if (area !== this.#area && this.#timer === undefined && !this.#failed) {
        // A viewport-only clamp must not replace the tab's unconstrained geometry.
        this.#area = area;
        return;
      }
      this.#area = area;
      this.#schedule();
    });
    const hidden = (): void => {
      if (document.visibilityState === "hidden") void this.save();
    };
    document.addEventListener("visibilitychange", hidden);
    return () => {
      clearTimeout(this.#timer);
      unsubscribe();
      document.removeEventListener("visibilitychange", hidden);
    };
  }

  /** Replaces the dock and preferences saved with the layout and saves them 2 s later. */
  update(state: DesktopState): void {
    this.#state = state;
    this.#schedule();
  }

  #schedule(): void {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(() => {
      this.#timer = undefined;
      this.#running = this.#running.then(() => this.save());
    }, SAVE_DELAY_MS);
  }

  /** Saves now when the layout changed since the last save. */
  async save(): Promise<void> {
    clearTimeout(this.#timer);
    this.#timer = undefined;
    const layout = this.#layoutBody();
    if (this.#options.session && layout !== this.#savedLayout) {
      try {
        this.#options.session.storage.setItem(
          windowLayoutKey(this.#options.session),
          layout,
        );
        this.#savedLayout = layout;
      } catch (error) {
        console.error(error);
      }
    }

    const body = this.#body();
    if (!this.savesPreferences || body === this.#saved) return;
    const before = this.#saved;
    this.#saved = body;
    try {
      await createApiClient<paths>(this.#options.api).PUT(
        "/api/v1/ui/desktop",
        { body: this.#preferences(), init: { keepalive: true } },
      );
      if (this.#saved === body) this.#failed = false;
    } catch (error) {
      // Unless a newer save started, the next save tries again.
      if (this.#saved === body) {
        this.#saved = before;
        this.#failed = true;
      }
      console.error(error);
    }
  }

  /** The server document contains persistent preferences and no tab-scoped windows. */
  #preferences() {
    const { v, dock } = this.#state;
    const { theme, contrast, motion } = appearanceOf(this.#state);
    return {
      v,
      windows: [],
      order: [],
      focused: null,
      dock: { ...dock, pinned: [...dock.pinned] },
      preferences: { theme, contrast, motion },
    };
  }

  #body(): string {
    return JSON.stringify(this.#preferences());
  }

  #layoutBody(): string {
    const { session } = this.#options;
    const layout = snapshot(this.#options.windows, this.#state);
    return JSON.stringify({
      v: 1,
      ...(session
        ? { account: session.accountId, household: session.householdId }
        : {}),
      windows: layout.windows,
      order: layout.order,
      focused: layout.focused,
    });
  }
}
