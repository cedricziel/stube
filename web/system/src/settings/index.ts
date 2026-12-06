/** The Settings app (design D21), `system:settings`. */
import type { ModuleContext, MountHandle } from "@stube/sdk";
import { mountApp } from "../mount.ts";
import Settings from "./Settings.svelte";

export function mount(el: HTMLElement, ctx: ModuleContext): MountHandle {
  return mountApp(Settings, el, ctx);
}
export type {
  AccountAccess,
  Appearance,
  AppearanceAccess,
  SettingsContext,
} from "./appearance.ts";
