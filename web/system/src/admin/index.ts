/** The household Admin app (design D21), `system:admin`. */
import type { ModuleContext, MountHandle } from "@stube/sdk";
import { mountApp } from "../mount.ts";
import Admin from "./Admin.svelte";

export function mount(el: HTMLElement, ctx: ModuleContext): MountHandle {
  return mountApp(Admin, el, ctx);
}
