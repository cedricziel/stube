/** The Files bundle's entry (files design D21): one `mount` per window. */
import {
  CONTRACT_VERSION,
  type ModuleContext,
  type MountHandle,
} from "@stube/sdk";
import { mount as mountComponent, unmount } from "svelte";
import App from "./App.svelte";

const major = (version: string): string => version.split(".")[0] ?? "";

export function mount(el: HTMLElement, ctx: ModuleContext): MountHandle {
  if (major(ctx.contractVersion) !== major(CONTRACT_VERSION))
    throw new Error("unsupported host");
  el.style.blockSize = "100%";
  const app = mountComponent(App, { target: el, props: { ctx } });
  return { unmount: () => unmount(app) };
}
