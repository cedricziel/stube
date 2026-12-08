/** What the dock shows (design D7, D9): pinned apps, then running apps that are not pinned. */
import { ICON_NAMES, type IconName } from "@stube/tokens/icons";
import type { ManifestModule } from "../boot/types.ts";
import type { WindowEntry, Windows } from "../context/windows.ts";

export interface DockItem {
  readonly module: ManifestModule;
  /** The app's windows, most recently used first. */
  readonly windows: readonly WindowEntry[];
  /** The sum of its windows' badges; null when none of them set one. */
  readonly badge: number | null;
}

/** The default pins (design D8): every enabled web app with a nav entry. */
export const defaultPinned = (modules: readonly ManifestModule[]): string[] =>
  modules.filter((m) => m.surface.nav && m.bundle).map((m) => m.id);

/** Pinned apps, then running apps that are not pinned. */
export function dockItems(
  modules: readonly ManifestModule[],
  pinned: readonly string[],
  windows: Windows,
): DockItem[] {
  const byApp = new Map<string, WindowEntry[]>();
  for (const { id } of windows.desktop.windows) {
    const entry = windows.get(id);
    if (entry)
      byApp.set(entry.module.id, [
        ...(byApp.get(entry.module.id) ?? []),
        entry,
      ]);
  }
  const shown = new Map<string, ManifestModule>();
  for (const id of pinned) {
    const module = modules.find((m) => m.id === id);
    if (module?.surface.nav && module.bundle) shown.set(id, module);
  }
  // Running apps in the order of their oldest open window, so focusing never moves an item.
  for (const { module } of windows.entries())
    if (module.surface.nav && module.bundle && !shown.has(module.id))
      shown.set(module.id, module);
  return [...shown.values()].map((module) => {
    const list = byApp.get(module.id) ?? [];
    let badge: number | null = null;
    for (const e of list) if (e.badge !== null) badge = (badge ?? 0) + e.badge;
    return { module, windows: list, badge };
  });
}

export const nameOf = (module: ManifestModule): string =>
  module.surface.nav?.name ?? module.id;

export const iconOf = (module: ManifestModule): IconName => {
  const icon = module.surface.nav?.icon;
  return ICON_NAMES.find((name) => name === icon) ?? "menu";
};

/** `Mod` is ⌘ on Apple platforms and Ctrl elsewhere (design D14). */
export const isMod = (
  event: Pick<MouseEvent, "ctrlKey" | "metaKey">,
  apple: boolean,
): boolean => (apple ? event.metaKey : event.ctrlKey);
