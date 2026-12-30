/**
 * Deep links (design D2, D15): `/app/<module>/<path>` opens that app at the path, and
 * `/?open=<global id>` opens the object. Afterwards the URL follows the focused window with
 * `replaceState`, so a reload neither repeats `?open=` nor loses the window.
 */
import { texts } from "../texts/index.ts";
import type { ObjectAccess, Unsubscribe } from "@stube/sdk";
import {
  closedLayer,
  isLayerStep,
  keepLayer,
  leavingLayer,
} from "@stube/ui/layers";
import type { ManifestModule } from "../boot/types.ts";
import type { Toasts } from "../context/toasts.ts";
import { ownRoute, type Windows } from "../context/windows.ts";
import { nameOf } from "../dock/dock.ts";

export interface DeepLinkEnv {
  /** The manifest's modules and the system apps. */
  readonly modules: readonly ManifestModule[];
  readonly windows: Windows;
  readonly objects: ObjectAccess;
  readonly toasts: Toasts;
}

/**
 * Opens what `href` points at. An app that is already open shows it: in the window at that route,
 * else in its latest one, so a link adds no second window. A window with unfinished input keeps
 * its route: the link gets a new window, or waits where the app may have only one.
 */
export async function openDeepLink(
  href: string,
  env: DeepLinkEnv,
): Promise<void> {
  const url = new URL(href);
  const { windows, toasts } = env;
  if (url.pathname === "/") {
    const id = url.searchParams.get("open");
    if (!id) return;
    try {
      await env.objects.open(id);
    } catch (error) {
      // A malformed id or a failing resolve looks the same to the person.
      console.error(error);
      toasts.show(texts().opening.noItem, { kind: "error" });
    }
    return;
  }
  if (!url.pathname.startsWith("/app/")) return;
  // `/app/system/<app>/…` (design D21) is the system app `system:<app>`, and so are the
  // short `/app/settings` and `/app/admin`, which no module is named.
  const route = (url.pathname.slice("/app".length) + url.search).replace(
    /^\/(?:system\/(?=[a-z])|(?=(?:settings|admin)(?:[/?]|$)))/,
    "/system:",
  );
  const moduleId = route.split(/[/?]/)[1] ?? "";
  const module = env.modules.find((m) => m.id === moduleId);
  if (!module) {
    toasts.show(texts().opening.notHere);
  } else if (!module.bundle) {
    toasts.show(texts().opening.notInBrowser(nameOf(module)));
  } else {
    // A module the session may not read opens anyway; its first request asks for access.
    // `/files/` is the app's root, `/files`, as the windows store it.
    const root = `/${module.id}/`;
    const own = ownRoute(
      module.id,
      route === root || route.startsWith(`${root}?`)
        ? `/${module.id}${route.slice(root.length)}`
        : route,
    );
    const open = windows.entries().find((e) => e.route === own);
    const latest = windows.desktop.windows.find((w) => w.app === module.id);
    if (open) windows.focus(open.id);
    else if (latest && !windows.holdsInput(latest.id)) {
      windows.focus(latest.id);
      windows.returnTo(latest.id, own);
    } else if (latest && !module.bundle.windows.multi) {
      windows.focus(latest.id);
      toasts.show(texts().opening.finishFirst);
    } else windows.open(module, { route: own });
  }
}

export interface Page {
  readonly location: { readonly pathname: string; readonly search: string };
  readonly history: Pick<
    History,
    "replaceState" | "pushState" | "back" | "state"
  >;
  readonly document: { title: string };
  addEventListener(
    type: "popstate",
    cb: (event: { state: unknown }) => void,
  ): void;
  removeEventListener(
    type: "popstate",
    cb: (event: { state: unknown }) => void,
  ): void;
}

export interface SyncOptions {
  /** Whether the shell is in compact mode (design D15); then every change gets its own entry. */
  readonly compact?: () => boolean;
  /** Back went past the first app, to the page the shell started on. */
  readonly onhome?: () => void;
}

/** What a history entry remembers: the window and its route. */
interface Entry {
  readonly window: string;
  readonly route: string;
  /** The entry that Back leads to. */
  readonly before?: { readonly window: string; readonly route: string };
}

const isEntry = (state: unknown): state is Entry =>
  typeof state === "object" &&
  state !== null &&
  typeof (state as Entry).window === "string" &&
  typeof (state as Entry).route === "string";

/**
 * Keeps the URL and `document.title` on the focused window from now on (design D7). In compact
 * mode each change pushes a history entry, and going back returns to the window and route of
 * the entry before. A replacing navigation to the route of that entry is a step back, so a view
 * that closes itself leaves nothing for Back to stop at. The steps that close a dialog are not
 * the shell's to follow (`@stube/ui` owns them); it only keeps their mark and its URL.
 */
export function syncLocation(
  windows: Windows,
  page: Page,
  { compact = () => false, onhome }: SyncOptions = {},
): Unsubscribe {
  /** Set while going back, so the steps there add no entries of their own. */
  let returning = false;
  /** Set until the browser has made a step back that was asked for here. */
  let stepping = false;
  /** Adds an entry only in compact mode, for a change that is not a replacing navigation. */
  const sync = (replace = false): void => {
    if (returning || stepping || leavingLayer()) return;
    const link = windows.deepLink();
    const focused = windows.focusedEntry();
    const { pathname, search } = page.location;
    const current = isEntry(page.history.state) ? page.history.state : null;
    const same =
      pathname + search === link &&
      (current?.window ?? null) === (focused?.id ?? null);
    if (!same) {
      const push = compact() && !replace && !windows.replacing;
      const before = push
        ? current && { window: current.window, route: current.route }
        : current?.before;
      const state: Entry | null = focused
        ? {
            window: focused.id,
            route: focused.route,
            ...(before ? { before } : {}),
          }
        : null;
      // A dialog that chose this screen leaves its entry behind; kept, Forward would
      // land on it and step back.
      if (push && closedLayer(page.history.state))
        page.history.replaceState(state, "", link);
      else if (push) page.history.pushState(state, "", link);
      else if (
        compact() &&
        windows.replacing &&
        before?.window === focused?.id &&
        before?.route === focused?.route
      ) {
        stepping = true;
        page.history.back();
      } else
        page.history.replaceState(
          keepLayer(page.history.state, state),
          "",
          link,
        );
    }
    const title = windows.documentTitle();
    if (page.document.title !== title) page.document.title = title;
  };
  const popped = (event: { state: unknown }): void => {
    const { state } = event;
    if (isLayerStep(event)) {
      sync();
      return;
    }
    if (stepping) {
      stepping = false;
      // The windows may have changed since. That is a step of its own.
      sync();
      return;
    }
    const entry = isEntry(state) ? windows.get(state.window) : undefined;
    if (!entry || !isEntry(state)) {
      if (compact()) onhome?.();
      // The URL shows what is on screen, not an entry of a closed window.
      sync(true);
      return;
    }
    returning = true;
    try {
      windows.focus(entry.id);
      windows.returnTo(entry.id, state.route);
    } finally {
      returning = false;
    }
    sync();
  };
  // The page the shell started on is already an entry.
  sync(true);
  page.addEventListener("popstate", popped);
  const unsubscribe = windows.subscribe(() => {
    sync();
  });
  return () => {
    unsubscribe();
    page.removeEventListener("popstate", popped);
  };
}
