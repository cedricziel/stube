/**
 * The services every window and background surface of a module shares (design D3). Events, drag
 * and drop, background surfaces and progress get their shell implementations in groups 22, 24
 * and 25; until then they answer as a host without those features would.
 */
import type {
  ApiAccess,
  ObjectAccess,
  SessionInfo,
  ThemeState,
} from "@stube/sdk";
import type { Session } from "../boot/types.ts";
import type { ModuleServices } from "./context.ts";
import type { Toasts } from "./toasts.ts";

export interface ServicesOptions {
  /** The current session; it changes when a re-authentication adds scopes. */
  session(): Session;
  readonly api: ApiAccess;
  readonly objects: ObjectAccess;
  readonly openModule: ModuleServices["openModule"];
  readonly toasts: Toasts;
  readonly theme: ThemeState;
  /** `navigator.language` and the resolved IANA time zone. */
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

/** Theme from the system's media queries; desktop preferences override it later (group 23). */
export function mediaTheme(matchMedia: Query): ThemeState {
  const queries = {
    dark: matchMedia("(prefers-color-scheme: dark)"),
    more: matchMedia("(prefers-contrast: more)"),
    reduce: matchMedia("(prefers-reduced-motion: reduce)"),
  };
  const theme: ThemeState = {
    get scheme() {
      return queries.dark.matches ? "dark" : "light";
    },
    get contrast() {
      return queries.more.matches ? "more" : "normal";
    },
    get reducedMotion() {
      return queries.reduce.matches;
    },
    onChange(cb) {
      const changed = (): void => {
        cb(theme);
      };
      for (const query of Object.values(queries))
        query.addEventListener("change", changed);
      return () => {
        for (const query of Object.values(queries))
          query.removeEventListener("change", changed);
      };
    },
  };
  return theme;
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
    progress: () => undefined,
  };
}
