/**
 * The shell's open windows: the window manager's geometry (`wm`) plus what modules set through
 * their window handles (title, badge, route, close guards). The desktop components render it.
 */
import { texts } from "../texts/index.ts";
import type {
  Intent,
  Playing,
  Unsubscribe,
  WindowState as HandleState,
} from "@stube/sdk";
import { toModulePath, toQualifiedPath } from "@stube/sdk";
import { untrack } from "svelte";
import { createSubscriber } from "svelte/reactivity";
import type { ManifestModule } from "../boot/types.ts";
import type { Places } from "../desktop/places.ts";
import * as wm from "../wm/index.ts";
import type { Toasts } from "./toasts.ts";

export interface WindowEntry {
  readonly id: string;
  readonly module: ManifestModule;
  readonly title: string;
  readonly badge: number | null;
  /** Module-qualified route with its query, such as `/files/folder/x?view=grid`. */
  readonly route: string;
  readonly intent: Intent | null;
  /** The module left the manifest (design D10); the window closes on the next interaction. */
  readonly turnedOff: boolean;
}

/** A keyboard move or resize from the window menu (design D14). */
export type AdjustMode = "move" | "resize";

export interface OpenOptions {
  /** Module-qualified route; the module's root when absent or outside the module. */
  readonly route?: string | undefined;
  readonly intent?: Intent | null | undefined;
  /** Opens another window of a multi-window app instead of reusing its latest one. */
  readonly newWindow?: boolean | undefined;
}

export interface WindowsOptions {
  readonly area: wm.Size;
  readonly compact?: boolean;
  /** `w_<uuidv7>`. */
  newId(): string;
  readonly toasts: Toasts;
  /** Where closed windows were, so an app comes back there. */
  readonly places?: Places | undefined;
}

type Guard = () => boolean | Promise<boolean>;

interface Listeners {
  readonly route: Set<() => void>;
  readonly state: Set<() => void>;
  readonly guards: Set<Guard>;
  readonly holders: Set<() => boolean>;
}

/** A size of the manifest: width and height, or nothing when either is missing. */
export function size([width, height]: readonly number[]) {
  return width !== undefined && height !== undefined
    ? { width, height }
    : undefined;
}

const isLocalPath = (path: string): boolean =>
  path.startsWith("/") && !path.startsWith("//") && !path.includes("\\");

const BASE = "http://module.invalid";

/**
 * The module-qualified route for a module-relative path with its query (`/folder/x?v=1` →
 * `/files/folder/x?v=1`). Throws on anything but one leading slash, so no path leaves the module.
 */
export function qualify(moduleId: string, path: string): string {
  if (!isLocalPath(path))
    throw new TypeError(`not a module-relative path: ${path}`);
  const url = new URL(path, BASE);
  return toQualifiedPath(moduleId, url.pathname) + url.search;
}

/** `route` normalised (dot segments, encoding) when it stays in the module, else its root. */
export function ownRoute(moduleId: string, route: string | undefined): string {
  if (route !== undefined && isLocalPath(route)) {
    const url = new URL(route, BASE);
    if (toModulePath(moduleId, url.pathname) !== null)
      return url.pathname + url.search;
  }
  return toQualifiedPath(moduleId, "/");
}

export interface PlayingWindow {
  readonly id: string;
  readonly sound: Playing;
  /** The song's cover, once it is known to come from this server. */
  readonly cover: string | null;
}

export class Windows {
  #desktop: wm.Desktop;
  /** The notice that offers to open a route anyway, by app. */
  readonly #refused = new Map<string, number>();
  readonly #entries = new Map<string, WindowEntry>();
  /** Modules that left the manifest; their new windows open turned off. */
  readonly #turnedOff = new Set<string>();
  readonly #listeners = new Map<string, Listeners>();
  #compact: boolean;
  #resizeRestore: {
    readonly area: wm.Size;
    readonly windows: readonly wm.WindowState[];
  } | null = null;
  #replacing = false;
  #playing: PlayingWindow | null = null;
  /** A phone shows Home over the windows, which stay as they are. */
  #home = false;
  readonly #changes = new Set<() => void>();
  /** Last reported `[focused, state]` per window, to fire `onStateChange` only on change. */
  readonly #states = new Map<string, string>();
  readonly #options: WindowsOptions;
  #adjust: {
    readonly id: string;
    readonly mode: AdjustMode;
    readonly before: wm.WindowState;
  } | null = null;
  /** Makes the getters reactive in Svelte components and effects. */
  readonly #track = createSubscriber((update) => this.subscribe(update));

  constructor(options: WindowsOptions) {
    this.#options = options;
    this.#desktop = wm.createDesktop(options.area);
    this.#compact = options.compact ?? false;
  }

  get desktop(): wm.Desktop {
    this.#track();
    return this.#desktop;
  }

  /** The unclamped geometry used for tab-session persistence during a viewport shrink. */
  get layoutDesktop(): wm.Desktop {
    const saved = this.#resizeRestore;
    return saved
      ? { ...this.#desktop, area: saved.area, windows: saved.windows }
      : this.#desktop;
  }

  get(id: string): WindowEntry | undefined {
    this.#track();
    return this.#entries.get(id);
  }

  /** The open windows in the order they opened. */
  entries(): WindowEntry[] {
    this.#track();
    return [...this.#entries.values()];
  }

  /** The window that has focus, if any is not minimised or set aside for Home. */
  focusedEntry(): WindowEntry | undefined {
    this.#track();
    const top = this.#front();
    return top && this.#entries.get(top.id);
  }

  /**
   * The song to show beside the windows, and the window that plays it. A phone shows one app at a
   * time, which shows its own song itself.
   */
  get playing(): PlayingWindow | null {
    this.#track();
    return this.#compact && this.#front()?.id === this.#playing?.id
      ? null
      : this.#playing;
  }

  /** The last song set is the one shown. */
  setPlaying(id: string, sound: Playing, cover: string | null): void {
    const entry = this.#entries.get(id);
    if (!entry || entry.turnedOff) return;
    this.#playing = { id, sound, cover };
    this.#emit();
  }

  /** Takes `sound` back, unless another song took its place. */
  endPlaying(sound: Playing | null): void {
    if (!this.#playing || this.#playing.sound !== sound) return;
    this.#playing = null;
    this.#emit();
  }

  /** Sets the window in front aside on a phone, until a window is opened or focused. */
  showHome(): void {
    if (!this.#compact || this.#home) return;
    this.#home = true;
    this.#setDesktop(this.#desktop, false);
  }

  #front(desktop = this.#desktop): wm.WindowState | undefined {
    return this.#home ? undefined : wm.focused(desktop);
  }

  handleState(id: string): { focused: boolean; state: HandleState } {
    const window = this.#desktop.windows.find((w) => w.id === id);
    const state: HandleState = window?.minimised
      ? "minimized"
      : window?.snapped?.zone === "maximised"
        ? "maximized"
        : "normal";
    return { focused: this.#front()?.id === id, state };
  }

  /**
   * Opens a window of `module`, or focuses one: a single-window app's window, or without a route
   * and `newWindow` the app's most recent window. Null when the window limit is reached.
   */
  open(module: ManifestModule, opts: OpenOptions = {}): string | null {
    const multi = module.bundle?.windows.multi ?? false;
    const route = ownRoute(module.id, opts.route);
    const latest = this.#desktop.windows.find((w) => w.app === module.id);
    if (latest && multi && !opts.newWindow && opts.route === undefined) {
      this.focus(latest.id);
      return latest.id;
    }
    const result = wm.open(
      this.#desktop,
      {
        app: module.id,
        multi,
        defaultSize: size(module.bundle?.windows.default_size ?? []),
        minSize: size(module.bundle?.windows.min_size ?? []),
        remembered: this.#options.places?.get(module.id),
      },
      this.#options.newId(),
    );
    if (result.outcome === "limit") {
      this.#options.toasts.show(texts().window.limit(wm.MAX_WINDOWS));
      return null;
    }
    if (result.outcome === "opened") {
      this.#entries.set(result.id, {
        id: result.id,
        module,
        title: module.surface.nav?.name ?? module.id,
        badge: null,
        route,
        intent: opts.intent ?? null,
        turnedOff: this.#turnedOff.has(module.id),
      });
      this.#listeners.set(result.id, {
        route: new Set(),
        state: new Set(),
        guards: new Set(),
        holders: new Set(),
      });
    } else if (opts.route !== undefined) {
      // Only an app with one window gets here: its input stays, whoever asked.
      this.#withdraw(module.id);
      if (
        this.#entries.get(result.id)?.route !== route &&
        this.holdsInput(result.id)
      )
        this.#refuse(module, route);
      else this.#setRoute(result.id, route);
    }
    this.#home = false;
    this.#setDesktop(result.desktop);
    return result.id;
  }

  /** Keeps the window as it is and leaves the person the choice to open `route` anyway. */
  #refuse(module: ManifestModule, route: string): void {
    const { finishFirst, openAnyway } = texts().opening;
    const run = (): void => {
      const window = this.#desktop.windows.find((w) => w.app === module.id);
      if (!window) this.open(module, { route });
      else {
        this.focus(window.id);
        this.returnTo(window.id, route);
      }
    };
    this.#refused.set(
      module.id,
      this.#options.toasts.show(finishFirst, {
        action: { label: openAnyway, run },
      }),
    );
  }

  /** A newer request for an app makes the choice about an older one moot. */
  #withdraw(app: string): void {
    const notice = this.#refused.get(app);
    if (notice !== undefined) this.#options.toasts.dismiss(notice);
    this.#refused.delete(app);
  }

  /**
   * Replaces every window with restored ones: `windows` most recently used first, `entries` in
   * the order they opened. Geometry is re-clamped to the current area.
   */
  restore(
    windows: readonly wm.WindowState[],
    entries: readonly Pick<WindowEntry, "id" | "module" | "route">[],
  ): void {
    this.#adjust = null;
    this.#entries.clear();
    this.#listeners.clear();
    this.#states.clear();
    for (const { id, module, route } of entries) {
      this.#entries.set(id, {
        id,
        module,
        title: module.surface.nav?.name ?? module.id,
        badge: null,
        route: ownRoute(module.id, route),
        intent: null,
        turnedOff: false,
      });
      this.#listeners.set(id, {
        route: new Set(),
        state: new Set(),
        guards: new Set(),
        holders: new Set(),
      });
    }
    const { area } = this.#desktop;
    this.#resizeRestore = null;
    const restored = { area, windows };
    if (this.#compact) {
      this.#setDesktop(restored);
      return;
    }
    const shown = wm.contain(restored, area);
    this.#setDesktop(shown);
    if (shown.windows.some((w, i) => moved(w, windows[i]))) {
      // Where they were saved returns once the area holds it again.
      const extent = geometryExtent(windows);
      this.#resizeRestore = {
        area: {
          width: Math.max(area.width, extent.width),
          height: Math.max(area.height, extent.height),
        },
        windows,
      };
    }
  }

  /** Applies a viewport resize while retaining the geometry to restore when the area grows. */
  resizeArea(area: wm.Size): void {
    if (this.#compact) return;
    let base = this.#desktop;
    const smaller =
      area.width < base.area.width || area.height < base.area.height;
    const saved = this.#resizeRestore;
    if (
      saved &&
      area.width >= saved.area.width &&
      area.height >= saved.area.height
    ) {
      base = { ...base, area: saved.area, windows: saved.windows };
      this.#resizeRestore = null;
    } else if (!saved && smaller) {
      this.#resizeRestore = { area: base.area, windows: base.windows };
    }
    const place = smaller && this.#resizeRestore ? wm.contain : wm.setArea;
    this.#setDesktop(place(base, area), false);
  }

  focus(id: string): void {
    this.#home = false;
    this.#setDesktop(wm.focus(this.#desktop, id));
  }

  minimise(id: string): void {
    this.#setDesktop(wm.minimise(this.#desktop, id));
  }

  toggleMaximise(id: string): void {
    this.#setDesktop(wm.toggleMaximise(this.#desktop, id));
  }

  /** The window being moved or resized from the keyboard, if any. */
  get adjusting(): { id: string; mode: AdjustMode } | null {
    this.#track();
    const adjust = this.#adjust;
    return adjust && { id: adjust.id, mode: adjust.mode };
  }

  /** Starts a keyboard move or resize of a window, focusing it; `adjustBy` then changes it. */
  startAdjust(id: string, mode: AdjustMode): void {
    this.endAdjust(true);
    const before = this.#desktop.windows.find((w) => w.id === id);
    if (!before) return;
    this.#adjust = { id, mode, before };
    this.focus(id);
  }

  /** Moves the window, or its bottom-right corner when resizing, by `delta` pixels. */
  adjustBy(delta: wm.Point): void {
    const adjust = this.#adjust;
    if (!adjust) return;
    const change = adjust.mode === "move" ? wm.nudge : wm.grow;
    this.#setDesktop(change(this.#desktop, adjust.id, delta));
  }

  /** Ends a keyboard move or resize; without `keep` the window gets its geometry back. */
  endAdjust(keep: boolean): void {
    const adjust = this.#adjust;
    if (!adjust) return;
    this.#adjust = null;
    if (keep) {
      this.#keepAdjusted(adjust);
      this.#emit();
    } else {
      const desktop = {
        ...this.#desktop,
        windows: this.#desktop.windows.map((w) =>
          w.id === adjust.id
            ? { ...w, rect: adjust.before.rect, snapped: adjust.before.snapped }
            : w,
        ),
      };
      // The area may have shrunk since the move started.
      this.#setDesktop(wm.setArea(desktop, desktop.area));
    }
  }

  /** Applies a window-manager change made by the desktop components (move, resize, snap). */
  update(change: (desktop: wm.Desktop) => wm.Desktop): void {
    this.#setDesktop(change(this.#desktop));
  }

  /**
   * Asks the close guards, then closes; false when a guard kept the window open. A turned-off
   * window closes without asking: its module's server side is gone.
   */
  async close(id: string): Promise<boolean> {
    if (!this.#entries.get(id)?.turnedOff && !(await this.#guardsAllow(id)))
      return false;
    this.keepPlace(id);
    if (!this.#entries.delete(id)) return true;
    if (this.#adjust?.id === id) this.#adjust = null;
    if (this.#playing?.id === id) this.#playing = null;
    this.#listeners.delete(id);
    this.#states.delete(id);
    this.#setDesktop(wm.close(this.#desktop, id));
    return true;
  }

  /**
   * Keeps a window's size and position for its app, when the person has chosen them or closes
   * it: closing the browser tab gives no later chance. A phone's screen says nothing about
   * where a window belongs.
   */
  keepPlace(id: string): void {
    const window = this.layoutDesktop.windows.find((w) => w.id === id);
    if (window && !this.#compact)
      this.#options.places?.set(
        window.app,
        window.snapped?.restore ?? window.rect,
      );
  }

  #keepAdjusted(adjust: { id: string; before: wm.WindowState }): void {
    const after = this.#desktop.windows.find((w) => w.id === adjust.id);
    if (after && after.rect !== adjust.before.rect) this.keepPlace(adjust.id);
  }

  /** Asks every window's close guards before the page goes away; false when one refuses. */
  async mayLeave(): Promise<boolean> {
    for (const id of this.#entries.keys())
      if (!(await this.#guardsAllow(id))) return false;
    return true;
  }

  async #guardsAllow(id: string): Promise<boolean> {
    for (const guard of this.#listeners.get(id)?.guards ?? []) {
      let ok = true;
      try {
        ok = await guard();
      } catch (error) {
        // A failing module must not make its window impossible to close.
        console.error(error);
      }
      if (!ok) return false;
    }
    return true;
  }

  /** Marks every window of `moduleId` turned off, also those opened later. */
  turnOff(moduleId: string): void {
    this.#turnedOff.add(moduleId);
    for (const entry of this.#entries.values())
      if (entry.module.id === moduleId && !entry.turnedOff) {
        if (this.#playing?.id === entry.id) this.#playing = null;
        this.#patch(entry.id, { turnedOff: true });
      }
  }

  setTitle(id: string, title: string): void {
    this.#patch(id, { title });
  }

  /** Only positive counts show; they are rounded down, and anything else clears the badge. */
  setBadge(id: string, badge: number | null): void {
    this.#patch(id, {
      badge:
        badge !== null && Number.isFinite(badge) && badge >= 1
          ? Math.floor(badge)
          : null,
    });
  }

  /**
   * Moves a window to a module-relative path such as `/folder/x?view=grid`. With `replace`, the
   * change takes no history entry of its own in compact mode.
   */
  navigate(id: string, path: string, replace = false): void {
    const entry = this.#entries.get(id);
    if (!entry) return;
    this.#replacing = replace;
    try {
      this.#setRoute(id, qualify(entry.module.id, path));
    } finally {
      this.#replacing = false;
    }
  }

  /** Whether the change being reported replaces the current route rather than adding one. */
  get replacing(): boolean {
    return this.#replacing;
  }

  /** One app at a time, full screen (design D15); geometry is left alone meanwhile. */
  get compact(): boolean {
    return this.#compact;
  }

  setCompact(compact: boolean): void {
    if (compact === this.#compact) return;
    this.#home = false;
    if (compact && !this.#resizeRestore) {
      this.#resizeRestore = {
        area: this.#desktop.area,
        windows: this.#desktop.windows,
      };
    } else if (!compact && !this.#resizeRestore) {
      this.#resizeRestore = {
        area: geometryExtent(this.#desktop.windows),
        windows: this.#desktop.windows,
      };
    }
    this.#compact = compact;
    // Window handles report the new presentation through their state listeners.
    for (const listeners of this.#listeners.values())
      for (const cb of listeners.state) cb();
    this.#emit();
  }

  /** Shows a module-qualified route in a window, such as one it had or one a link names. */
  returnTo(id: string, route: string): void {
    const entry = this.#entries.get(id);
    if (!entry) return;
    this.#withdraw(entry.module.id);
    this.#setRoute(id, ownRoute(entry.module.id, route));
  }

  onRoute(id: string, cb: () => void): Unsubscribe {
    return this.#listen(id, "route", cb);
  }

  onState(id: string, cb: () => void): Unsubscribe {
    return this.#listen(id, "state", cb);
  }

  guard(id: string, cb: Guard): Unsubscribe {
    return this.#listen(id, "guards", cb);
  }

  /** Lets `cb` say that the window holds input that another route would drop. */
  holder(id: string, cb: () => boolean): Unsubscribe {
    return this.#listen(id, "holders", cb);
  }

  holdsInput(id: string): boolean {
    return [...(this.#listeners.get(id)?.holders ?? [])].some((cb) => cb());
  }

  /** Runs `cb` after every change, for rendering. */
  subscribe(cb: () => void): Unsubscribe {
    this.#changes.add(cb);
    return () => this.#changes.delete(cb);
  }

  /** The URL of the focused window (`/app/files/folder/x`), or `/` without one. */
  deepLink(): string {
    const entry = this.focusedEntry();
    return entry ? `/app${entry.route}` : "/";
  }

  /** `document.title`: the focused window's title followed by "· Stube" (design D7). */
  documentTitle(): string {
    const entry = this.focusedEntry();
    return entry ? `${entry.title} · Stube` : "Stube";
  }

  #listen<K extends keyof Listeners>(
    id: string,
    kind: K,
    cb: Listeners[K] extends Set<infer T> ? T : never,
  ): Unsubscribe {
    const set = this.#listeners.get(id)?.[kind] as Set<typeof cb> | undefined;
    set?.add(cb);
    return () => set?.delete(cb);
  }

  #setRoute(id: string, route: string): void {
    this.#patch(id, { route });
    for (const cb of this.#listeners.get(id)?.route ?? []) cb();
  }

  #patch(id: string, change: Partial<WindowEntry>): void {
    const entry = this.#entries.get(id);
    if (!entry) return;
    this.#entries.set(id, { ...entry, ...change });
    this.#emit();
  }

  #setDesktop(desktop: wm.Desktop, carry = true): void {
    if (carry && this.#resizeRestore) {
      this.#resizeRestore = carried(
        this.#resizeRestore,
        this.#desktop,
        desktop,
      );
    }
    this.#desktop = desktop;
    // Focusing another window ends a keyboard move or resize where it is.
    const adjust = this.#adjust;
    if (adjust && this.#front(desktop)?.id !== adjust.id) {
      this.#adjust = null;
      this.#keepAdjusted(adjust);
    }
    for (const [id, listeners] of this.#listeners) {
      const { focused, state } = this.handleState(id);
      const key = `${String(focused)} ${state}`;
      const before = this.#states.get(id);
      this.#states.set(id, key);
      if (before !== undefined && before !== key)
        for (const cb of listeners.state) cb();
    }
    this.#emit();
  }

  /**
   * Tells the shell's listeners. They read the windows, so without `untrack` a module's effect
   * that sets its title would run again on every change of any window: two of them never settle.
   */
  #emit(): void {
    untrack(() => {
      for (const cb of this.#changes) cb();
    });
  }
}

/** Whether two states of a window differ in the geometry that is saved. */
function moved(a: wm.WindowState, b: wm.WindowState | undefined): boolean {
  const from = b?.snapped?.restore ?? b?.rect;
  const to = a.snapped?.restore ?? a.rect;
  return (
    a.snapped?.zone !== b?.snapped?.zone ||
    to.x !== from?.x ||
    to.y !== from.y ||
    to.width !== from.width ||
    to.height !== from.height
  );
}

/**
 * The saved geometry after a change: a window that was moved, resized or snapped keeps its new
 * place, any other still returns to the saved one.
 */
function carried<Saved extends { readonly windows: readonly wm.WindowState[] }>(
  saved: Saved,
  from: wm.Desktop,
  to: wm.Desktop,
): Saved {
  return {
    ...saved,
    windows: to.windows.map((window) => {
      const before = from.windows.find((w) => w.id === window.id);
      const kept = saved.windows.find((w) => w.id === window.id);
      return kept &&
        before?.rect === window.rect &&
        before.snapped === window.snapped
        ? { ...window, rect: kept.rect, snapped: kept.snapped }
        : window;
    }),
  };
}

function geometryExtent(windows: readonly wm.WindowState[]): wm.Size {
  return windows.reduce(
    (area, window) => {
      const rect = window.snapped?.restore ?? window.rect;
      return {
        width: Math.max(area.width, rect.x + rect.width),
        height: Math.max(area.height, rect.y + rect.height),
      };
    },
    { width: 1, height: 1 },
  );
}
