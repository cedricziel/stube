/**
 * The services every window and background surface of a module shares (design D3). Events, drag
 * and drop and background surfaces get their shell implementations in groups 22, 24 and 25;
 * until then they answer as a host without those features would.
 */
import type {
  ApiAccess,
  ObjectAccess,
  SessionInfo,
  ThemeState,
} from "@stube/sdk";
import type { Session } from "../boot/types.ts";
import type { ModuleServices } from "./context.ts";
import type { Progress } from "./progress.ts";
import type { Toasts } from "./toasts.ts";

export interface ServicesOptions {
  /** The current session; it changes when a re-authentication adds scopes. */
  session(): Session;
  readonly api: ApiAccess;
  readonly objects: ObjectAccess;
  readonly openModule: ModuleServices["openModule"];
  readonly toasts: Toasts;
  readonly progress: Progress;
  readonly theme: ThemeState;
  /** The person's language and the resolved IANA time zone. */
  readonly locale: string;
  readonly timeZone: string;
}

export function sessionInfo(
  session: Session,
  locale: string,
  timeZone: string,
): SessionInfo {
  return {
    kind: "user",
    accountId: session.account_id,
    householdId: session.household_id,
    role: session.role,
    displayName: session.display_name,
    locale,
    timeZone,
    scopes: session.scopes,
  };
}

type Query = (query: string) => {
  readonly matches: boolean;
  addEventListener(type: "change", cb: () => void): void;
  removeEventListener(type: "change", cb: () => void): void;
};

/** The person's choices; `"system"` (or anything unknown) follows the media queries. */
export interface Preferences {
  /** `"light"`, `"dark"` or `"system"`. */
  readonly theme: string;
  /** `"more"` or `"system"`. */
  readonly contrast: string;
  /** `"reduced"` or `"system"`. */
  readonly motion: string;
}

export interface ShellTheme {
  /** What modules see; read-only, so only the shell changes the preferences. */
  readonly state: ThemeState;
  /** Applies the person's choices on top of the system settings. */
  readonly prefer: (preferences: Preferences) => void;
}

const SYSTEM: Preferences = {
  theme: "system",
  contrast: "system",
  motion: "system",
};

/** Theme from the desktop preferences, falling back to the system's media queries. */
export function shellTheme(matchMedia: Query): ShellTheme {
  const queries = {
    dark: matchMedia("(prefers-color-scheme: dark)"),
    more: matchMedia("(prefers-contrast: more)"),
    reduce: matchMedia("(prefers-reduced-motion: reduce)"),
  };
  let chosen = SYSTEM;
  const listeners = new Set<(theme: ThemeState) => void>();
  const changed = (): void => {
    for (const cb of listeners) cb(state);
  };
  for (const query of Object.values(queries))
    query.addEventListener("change", changed);
  const state: ThemeState = {
    get scheme() {
      if (chosen.theme === "light" || chosen.theme === "dark")
        return chosen.theme;
      return queries.dark.matches ? "dark" : "light";
    },
    get contrast() {
      return chosen.contrast === "more" || queries.more.matches
        ? "more"
        : "normal";
    },
    get reducedMotion() {
      return chosen.motion === "reduced" || queries.reduce.matches;
    },
    onChange(cb) {
      // One entry per subscription, so subscribing a callback twice needs two unsubscribes.
      const entry = (theme: ThemeState): void => {
        cb(theme);
      };
      listeners.add(entry);
      return () => {
        listeners.delete(entry);
      };
    },
  };
  return {
    state,
    prefer: (preferences) => {
      chosen = preferences;
      changed();
    },
  };
}

/**
 * Mirrors the theme into `data-theme`, `data-contrast` and `data-motion` on `el`, which the
 * token and component styles select on. `only` limits it to some of them.
 */
export function reflectTheme(
  theme: ThemeState,
  el: HTMLElement,
  only: readonly ("theme" | "contrast" | "motion")[] = [
    "theme",
    "contrast",
    "motion",
  ],
): () => void {
  const apply = (): void => {
    const values = {
      theme: theme.scheme,
      contrast: theme.contrast,
      motion: theme.reducedMotion ? "reduce" : "normal",
    };
    for (const name of only) el.dataset[name] = values[name];
  };
  apply();
  return theme.onChange(apply);
}

/**
 * The text styles multiply by `--text-scale`. Here it is the font size set in the browser, which
 * `shell.css` keeps between what the pages fit. No event tells of a change, so an unseen element
 * of that width is watched. Its own text has the usual size: where Safari makes only the text
 * bigger, both sizes grow, and the text is not enlarged a second time.
 */
export function reflectTextSize(root: HTMLElement): () => void {
  const probe = document.createElement("div");
  probe.style.cssText =
    "position:absolute;width:1rem;font-size:16px;visibility:hidden";
  root.append(probe);
  const size = (el: Element) => parseFloat(getComputedStyle(el).fontSize);
  const apply = (): void => {
    root.style.setProperty("--text-scale", String(size(root) / size(probe)));
  };
  apply();
  const watch = new ResizeObserver(apply);
  watch.observe(probe);
  return () => {
    watch.disconnect();
    probe.remove();
  };
}

export function createServices(options: ServicesOptions): ModuleServices {
  const { toasts } = options;
  return {
    get session() {
      return sessionInfo(options.session(), options.locale, options.timeZone);
    },
    api: options.api,
    theme: options.theme,
    objects: options.objects,
    openModule: options.openModule,
    toast: (message, opts) => {
      toasts.show(message, opts);
    },
    events: { subscribe: () => () => undefined },
    dnd: {
      pointerDrag: false,
      draggable: () => () => undefined,
      dropTarget: () => () => undefined,
      offer: () => undefined,
    },
    background: {
      start: (surfaceId) =>
        Promise.reject(
          new Error(`background surface ${surfaceId} is not available yet`),
        ),
      stop: () => undefined,
      running: () => false,
    },
    progress: (module, taskId, state) => {
      options.progress.report(module, taskId, state);
    },
  };
}
