import type { ModuleContext } from "@stube/sdk";

/** The desktop `preferences` and dock position (design D8) that Appearance changes. */
export interface Appearance {
  readonly theme: "system" | "light" | "dark";
  readonly contrast: "system" | "more";
  readonly motion: "system" | "reduced";
  readonly dock: "bottom" | "left" | "right";
}

/** The shell's side of Appearance: a change applies at once and is saved with the desktop. */
export interface AppearanceAccess {
  current(): Appearance;
  set(change: Partial<Appearance>): void;
  /** False when the desktop could not be read; changes then last until the page reloads. */
  readonly saved: boolean;
}

/** The shell adds `appearance` only to its own Settings windows. */
export interface SettingsContext extends ModuleContext {
  readonly appearance?: AppearanceAccess;
}
