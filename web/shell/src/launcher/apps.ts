/** The launcher's Apps section (design D9): enabled apps with nav entries and the system apps. */
import { texts } from "../texts/index.ts";
import type { IconName } from "@stube/tokens/icons";
import type { Manifest, ManifestModule } from "../boot/types.ts";
import { qualify, type Windows } from "../context/windows.ts";
import { iconOf, nameOf } from "../dock/dock.ts";

export interface LauncherApp {
  /** A module id, a `system:<app>` id, or a validated global dynamic app id. */
  readonly id: string;
  readonly name: string;
  readonly icon: IconName;
  /** Null for a system app; the declaring module for a dynamic app. */
  readonly module: ManifestModule | null;
  /** A module-relative route, only for a dynamic app. */
  readonly route?: string | undefined;
}

export type SystemApp = "search" | "settings" | "admin";

/** Static and discovered launcher apps together, without duplicate IDs. */
export function withDynamicApps(
  apps: readonly LauncherApp[],
  dynamic: readonly LauncherApp[],
): LauncherApp[] {
  return [
    ...new Map([...apps, ...dynamic].map((app) => [app.id, app])).values(),
  ];
}

export const SYSTEM_ICONS: Record<SystemApp, IconName> = {
  search: "search",
  settings: "settings",
  admin: "admin",
};

/**
 * The server lists only the system apps the person may use, so Admin is absent for members.
 * Search has no view of its own: the launcher's field is the search.
 */
export function launcherApps(manifest: Manifest): LauncherApp[] {
  return [
    ...manifest.modules
      .filter((m) => m.surface.nav && m.bundle)
      .map((m) => ({ id: m.id, name: nameOf(m), icon: iconOf(m), module: m })),
    ...manifest.system_apps
      .filter(
        (app): app is SystemApp => app !== "search" && app in SYSTEM_ICONS,
      )
      .map((app) => ({
        id: `system:${app}`,
        name: texts().systemApps[app],
        icon: SYSTEM_ICONS[app],
        module: null,
      })),
  ];
}

/** Apps whose name contains `query`, ignoring case; names that start with it first. */
export function filterApps(
  apps: readonly LauncherApp[],
  query: string,
): LauncherApp[] {
  const q = query.trim().toLowerCase();
  const at = (app: LauncherApp) => app.name.toLowerCase().indexOf(q);
  return [
    ...apps.filter((app) => at(app) === 0),
    ...apps.filter((app) => at(app) > 0),
  ];
}

/**
 * Opens an app, keeping a dynamic app's validated global id in its module route. An existing
 * window of the declaring module is navigated and focused before a new one is opened, unless
 * it holds unfinished input.
 */
export function openLauncherApp(
  windows: Pick<
    Windows,
    "entries" | "navigate" | "focus" | "holdsInput" | "open"
  >,
  app: LauncherApp,
): void {
  const module = app.module;
  if (!module) return;
  if (app.route === undefined) {
    windows.open(module);
    return;
  }
  const existing = windows
    .entries()
    .filter((entry) => entry.module.id === module.id);
  const target = existing[existing.length - 1];
  if (target && !windows.holdsInput(target.id)) {
    windows.navigate(target.id, app.route);
    windows.focus(target.id);
    return;
  }
  windows.open(module, { route: qualify(module.id, app.route) });
}
