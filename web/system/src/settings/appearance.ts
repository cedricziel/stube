import type { ModuleContext } from "@stube/sdk";
import { appName } from "../format.ts";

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

/** The shell's account actions; they leave the page once the open windows agree. */
export interface AccountAccess {
  /** Binds the session to household `id` and reloads; throws the problem when it fails. */
  switchTo(id: string): Promise<void>;
  /** How many notes have text that only this device has. */
  unsaved(): Promise<{ readonly here: number; readonly elsewhere: number }>;
  /**
   * Text that only this device has stays, unless the person agreed to `forget` it. `first` runs
   * once every window agreed to close, and not at all when one does not.
   */
  signOut(options?: {
    readonly forget?: boolean;
    readonly first?: () => Promise<void>;
  }): Promise<void>;
  /** Loads Stube again; false when an open window refuses to close. */
  restart(): Promise<boolean>;
}

/** The shell adds `appearance` and `account` only to its own Settings windows. */
export interface SettingsContext extends ModuleContext {
  readonly appearance?: AppearanceAccess;
  readonly account?: AccountAccess;
  /** The apps' names by module id, as the desktop shows them. */
  readonly appNames?: Readonly<Record<string, string>>;
}

/** Names an app by its id as the desktop does, or in English where the desktop did not say. */
export const appNames =
  (ctx: ModuleContext) =>
  (id: string): string =>
    (ctx as SettingsContext).appNames?.[id] ?? appName(id);
