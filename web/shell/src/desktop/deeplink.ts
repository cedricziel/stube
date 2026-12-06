/**
 * Deep links (design D2, D15): `/app/<module>/<path>` opens that app at the path, and
 * `/?open=<global id>` opens the object. Afterwards the URL follows the focused window with
 * `replaceState`, so a reload neither repeats `?open=` nor loses the window.
 */
import type { ObjectAccess, Unsubscribe } from "@stube/sdk";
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

/** Opens what `href` points at; a module route that is already open is focused instead. */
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
      toasts.show("This item was not found.", { kind: "error" });
    }
    return;
  }
  if (!url.pathname.startsWith("/app/")) return;
  // `/app/system/<app>/…` (design D21) is the system app `system:<app>`.
  const route = (url.pathname.slice("/app".length) + url.search).replace(
    /^\/system\/(?=[a-z])/,
    "/system:",
  );
  const moduleId = route.split(/[/?]/)[1] ?? "";
  const module = env.modules.find((m) => m.id === moduleId);
  if (!module) {
    toasts.show("This app is not available in this household.");
  } else if (!module.bundle) {
    toasts.show(`${nameOf(module)} cannot be opened in the browser.`);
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
    if (open) windows.focus(open.id);
    else windows.open(module, { route: own, newWindow: true });
  }
}

export interface Page {
  readonly location: { readonly pathname: string; readonly search: string };
  readonly history: Pick<History, "replaceState">;
  readonly document: { title: string };
}

/** Keeps the URL and `document.title` on the focused window from now on (design D7). */
export function syncLocation(windows: Windows, page: Page): Unsubscribe {
  const sync = (): void => {
    const link = windows.deepLink();
    const { pathname, search } = page.location;
    if (pathname + search !== link) page.history.replaceState(null, "", link);
    const title = windows.documentTitle();
    if (page.document.title !== title) page.document.title = title;
  };
  sync();
  return windows.subscribe(sync);
}
