/** The Settings app (design D21), `system:settings`. */
import type { ModuleContext, MountHandle } from "@stube/sdk";
import { mountTranslated } from "../mount.ts";
import Settings from "./Settings.svelte";

export function mount(
  el: HTMLElement,
  ctx: ModuleContext,
): MountHandle | Promise<MountHandle> {
  return mountTranslated(Settings, el, ctx);
}
export type {
  AccountAccess,
  Appearance,
  AppearanceAccess,
  SettingsContext,
} from "./appearance.ts";
