/** The launcher's Apps section (design D9): enabled apps with nav entries and the system apps. */
import type { IconName } from "@stube/tokens/icons";
import type { Manifest, ManifestModule } from "../boot/types.ts";
import { iconOf, nameOf } from "../dock/dock.ts";

export interface LauncherApp {
  /** A module id, or `system:<app>`. */
  readonly id: string;
  readonly name: string;
  readonly icon: IconName;
  /** Null for a system app. */
  readonly module: ManifestModule | null;
}

export const SYSTEM_APPS: Record<
  Manifest["system_apps"][number],
  [string, IconName]
> = {
  search: ["Search", "search"],
  settings: ["Settings", "settings"],
  admin: ["Admin", "admin"],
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
      .filter((app) => app !== "search")
      .map((app) => {
        const [name, icon] = SYSTEM_APPS[app];
        return { id: `system:${app}`, name, icon, module: null };
      }),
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
