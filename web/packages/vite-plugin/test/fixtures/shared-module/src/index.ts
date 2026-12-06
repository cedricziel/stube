import { mount as mountComponent, unmount } from "svelte";
import {
  CONTRACT_VERSION,
  type ModuleContext,
  type MountHandle,
} from "@stube/sdk";
import App from "./App.svelte";

export function mount(el: HTMLElement, ctx: ModuleContext): MountHandle {
  if (!ctx.contractVersion.startsWith(CONTRACT_VERSION.split(".")[0] ?? ""))
    throw new Error("unsupported host");
  const app = mountComponent(App, { target: el, props: { ctx } });
  return { unmount: () => unmount(app) };
}
