/** The household Admin app (design D21), `system:admin`. */
import type { ModuleContext, MountHandle } from "@stube/sdk";
import { mountTranslated } from "../mount.ts";
import { loadAdminTexts } from "../texts/admin/index.ts";
import Admin from "./Admin.svelte";

export function mount(
  el: HTMLElement,
  ctx: ModuleContext,
): MountHandle | Promise<MountHandle> {
  return mountTranslated(Admin, el, ctx, loadAdminTexts);
}
