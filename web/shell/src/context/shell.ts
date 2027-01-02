/**
 * Puts the shell's services together after boot: windows, toasts, `ctx.api` with
 * re-authentication, `ctx.objects`, and the context factory the window components use.
 */
import { places } from "../desktop/places.ts";
import { forget, unsaved } from "@stube/kept";
import type { ModuleContext, Unsubscribe } from "@stube/sdk";
import { type Booted, returnTarget } from "../boot/boot.ts";
import type { Session } from "../boot/types.ts";
import { type Account, createAccount } from "./account.ts";
import { createApi } from "./api.ts";
import { createModuleContext, type ModuleServices } from "./context.ts";
import { localeFor } from "./locale.ts";
import { createObjects } from "./objects.ts";
import {
  createReauth,
  type ReauthPurpose,
  type ReauthRequest,
} from "./reauth.ts";
import { Progress } from "./progress.ts";
import { createServices, type ShellTheme } from "./services.ts";
import { Toasts } from "./toasts.ts";
import { Windows } from "./windows.ts";
import { texts } from "../texts/index.ts";
import type { Appearance, AppearanceAccess } from "@stube/system/settings";
import {
  appearanceOf,
  changesTheme,
  withAppearance,
} from "../desktop/appearance.ts";
import { openDeepLink } from "../desktop/deeplink.ts";
import { systemModules } from "../system.ts";
import {
  type DesktopState,
  type WindowLayoutStorage,
  defaultState,
  loadDesktop,
  loadWindowLayout,
  Persistence,
  type PersistenceOptions,
  restoreDesktop,
} from "../desktop/persist.ts";

export interface ShellEnv {
  readonly origin: string;
  readonly fetch: (input: string, init?: RequestInit) => Promise<Response>;
  readonly windowStorage: WindowLayoutStorage;
  /** Outlives the tab; absent where the browser offers none. */
  readonly deviceStorage?: Pick<Storage, "getItem" | "setItem"> | undefined;
  readonly compact: boolean;
  /** The system settings; the stored desktop preferences go on top once loaded. */
  readonly theme: ShellTheme;
  readonly openPopup: (url: string) => { readonly closed: boolean } | null;
  readonly onFocus: (cb: () => void) => () => void;
  readonly channel: (name: string) => BroadcastChannel;
  readonly assign: (url: string) => void;
  readonly reload: () => void;
  readonly newId: () => string;
  readonly newKey: () => string;
  readonly area: { readonly width: number; readonly height: number };
  /** The device's. */
  readonly locale: string;
  readonly timeZone: string;
  /** Watched for `visibilitychange`, to save the desktop when the page is hidden. */
  readonly document: PersistenceOptions["document"];
}

/** Settings windows change the dock position and preferences through this. */
export interface ShellAppearance extends AppearanceAccess {
  onChange(cb: (appearance: Appearance) => void): Unsubscribe;
}

export interface Shell {
  /** The person's language and formats, as windows get them. */
  readonly locale: string;
  readonly api: ModuleContext["api"];
  /** For what the shell reads by itself: a refusal is an answer, and nobody is asked to sign in. */
  readonly quietApi: ModuleContext["api"];
  readonly objects: ModuleContext["objects"];
  readonly windows: Windows;
  readonly toasts: Toasts;
  /** The tasks modules report through `ctx.progress`. */
  readonly progress: Progress;
  readonly account: Account;
  /** Notifies session-scoped state when the account or household changes or ends. */
  onSessionChange(cb: () => void): Unsubscribe;
  readonly appearance: ShellAppearance;
  /** The re-authentication question waiting for an answer, if any. */
  reauthRequest(): ReauthRequest | null;
  onReauthRequest(cb: () => void): Unsubscribe;
  /** The context for one mount of window `windowId`. */
  context(windowId: string, signal: AbortSignal): ModuleContext;
  /**
   * Restores the stored desktop and saves its changes from then on. Without a stored state it
   * starts empty and never saves, so it never overwrites a layout it could not read.
   */
  loadDesktop(): Promise<DesktopState>;
  /** Whether the shell shows one app at a time (design D15). */
  readonly compact: boolean;
  /** Switches compact mode, which neither saves nor changes the stored layout. */
  setCompact(compact: boolean): void;
  /** Opens what a deep link (`/app/…` or `/?open=…`) points at. */
  openLocation(href: string): Promise<void>;
}

interface AskedFor {
  readonly purpose: ReauthPurpose;
  readonly module: string | undefined;
  readonly waiting?: boolean;
}

export function createShell(booted: Booted, env: ShellEnv): Shell {
  const toasts = new Toasts();
  const progress = new Progress();
  const windows = new Windows({
    area: env.area,
    compact: env.compact,
    newId: env.newId,
    places:
      env.deviceStorage && places(env.deviceStorage, booted.session.account_id),
    toasts,
  });
  const modules = () => booted.manifest.modules;
  /** What windows can show: modules and system apps. */
  const openable = () => [...booted.manifest.modules, ...systemModules()];

  let session = booted.session;
  // Fixed until the page loads again, so that all windows agree.
  const locale = localeFor(session.language, env.locale);
  let persistence: Persistence | null = null;
  let desktop: DesktopState | null = null;
  /** A deep link being opened, so a sign-in redirect on the way returns to it. */
  let pendingLink: string | null = null;
  // Questions for different purposes wait in line; the dialog shows the first.
  const questions: ReauthRequest[] = [];
  const listeners = new Set<() => void>();
  const changed = (): void => {
    for (const cb of listeners) cb();
  };

  /** Puts a question in line; returns what takes it back unanswered. */
  const ask = (
    { purpose, module, waiting }: AskedFor,
    answered: (ok: boolean) => void,
  ): (() => void) => {
    const app = modules().find((m) => m.id === module)?.surface.nav?.name;
    const withdraw = (): boolean => {
      const at = questions.indexOf(question);
      if (at < 0) return false;
      questions.splice(at, 1);
      changed();
      return true;
    };
    const question: ReauthRequest = {
      purpose,
      app: app ?? module,
      waiting,
      answer: (ok) => {
        if (withdraw()) answered(ok);
      },
    };
    questions.push(question);
    changed();
    return withdraw;
  };

  const askAgain = createReauth({
    confirm: (purpose, module) =>
      new Promise((resolve) => ask({ purpose, module }, resolve)),
    waiting: (purpose, module, cancel) =>
      ask({ purpose, module, waiting: true }, cancel),
    openPopup: env.openPopup,
    onFocus: env.onFocus,
    channel: env.channel,
    saveDesktop: () => persistence?.save() ?? Promise.resolve(),
    assign: env.assign,
    deepLink: () => pendingLink ?? windows.deepLink(),
  });
  /** A new sign-in can change the scopes modules see, so the session is read again. */
  const reauth: typeof askAgain = async (purpose, module) => {
    if (!(await askAgain(purpose, module))) return false;
    try {
      const response = await env.fetch("/bff/session", {
        credentials: "same-origin",
        headers: { accept: "application/json" },
      });
      if (response.ok) session = (await response.json()) as Session;
    } catch (error) {
      console.error(error);
    }
    return true;
  };
  const access = {
    origin: env.origin,
    fetch: env.fetch,
    csrfToken: () => session.csrf_token,
    newKey: env.newKey,
    moduleIds: () => modules().map((m) => m.id),
  };
  const api = createApi({ ...access, reauth });
  const quietApi = createApi({
    ...access,
    reauth: () => Promise.resolve(false),
  });
  const { objects, openModule } = createObjects({
    api,
    modules: openable,
    windows,
    toasts,
  });
  const services: ModuleServices = createServices({
    session: () => session,
    api,
    objects,
    openModule,
    toasts,
    progress,
    theme: env.theme.state,
    locale,
    timeZone: env.timeZone,
  });

  const appearanceListeners = new Set<(appearance: Appearance) => void>();
  const appearance: ShellAppearance = {
    current: () => appearanceOf(desktop ?? defaultState(modules())),
    get saved() {
      return persistence?.savesPreferences ?? false;
    },
    set(change) {
      desktop = withAppearance(desktop ?? defaultState(modules()), change);
      if (changesTheme(change)) env.theme.prefer(desktop.preferences);
      persistence?.update(desktop);
      const now = appearanceOf(desktop);
      for (const cb of appearanceListeners) cb(now);
    },
    onChange(cb) {
      appearanceListeners.add(cb);
      return () => appearanceListeners.delete(cb);
    },
  };

  const sessionListeners = new Set<() => void>();
  const person = {
    kind: "user",
    accountId: booted.session.account_id,
    householdId: booted.session.household_id,
  } as const;
  const account = createAccount({
    api,
    reload: env.reload,
    assign: env.assign,
    unsaved: () => unsaved(person),
    forget: async () => {
      const gone = await forget(person);
      if (!gone) toasts.show(texts().account.notDeleted, { kind: "error" });
      return gone;
    },
    mayLeave: () => windows.mayLeave(),
    windowStorage: env.windowStorage,
    onSessionChange: () => {
      for (const cb of sessionListeners) cb();
    },
  });

  return {
    locale,
    api,
    quietApi,
    objects,
    windows,
    toasts,
    progress,
    appearance,
    account,
    onSessionChange: (cb) => {
      sessionListeners.add(cb);
      return () => sessionListeners.delete(cb);
    },
    reauthRequest: () => questions[0] ?? null,
    onReauthRequest: (cb) => {
      listeners.add(cb);
      return () => listeners.delete(cb);
    },
    context: (windowId, signal) => {
      const ctx = createModuleContext({
        windows,
        windowId,
        services,
        signal,
      });
      return windows.get(windowId)?.module.id === "system:settings"
        ? Object.assign(ctx, {
            appearance,
            account,
            appNames: Object.fromEntries(
              modules().flatMap(({ id, surface }) =>
                surface.nav ? [[id, surface.nav.name]] : [],
              ),
            ),
          })
        : ctx;
    },
    async loadDesktop() {
      const windowSession = {
        storage: env.windowStorage,
        accountId: session.account_id,
        householdId: session.household_id,
      };
      const stored = await loadDesktop(api, { session: windowSession });
      if (!stored) {
        desktop = {
          ...defaultState(modules()),
          ...loadWindowLayout(windowSession),
        };
        restoreDesktop(windows, desktop, openable());
        persistence = new Persistence({
          api,
          windows,
          state: desktop,
          document: env.document,
          session: windowSession,
          savePreferences: false,
        });
        persistence.start();
        return desktop;
      }
      desktop = stored;
      env.theme.prefer(stored.preferences);
      restoreDesktop(windows, stored, openable());
      persistence = new Persistence({
        api,
        windows,
        state: stored,
        document: env.document,
        session: windowSession,
      });
      persistence.start();
      return stored;
    },
    get compact() {
      return windows.compact;
    },
    setCompact(value) {
      if (value === windows.compact) return;
      windows.setCompact(value);
    },
    async openLocation(href) {
      pendingLink = returnTarget(href);
      try {
        await openDeepLink(href, {
          modules: openable(),
          windows,
          objects,
          toasts,
        });
      } finally {
        pendingLink = null;
      }
    },
  };
}
