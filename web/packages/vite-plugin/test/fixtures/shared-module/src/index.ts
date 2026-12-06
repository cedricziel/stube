import { mount as mountComponent, unmount } from "svelte";
import type { ModuleContext, MountHandle } from "@stube/sdk";
import App from "./App.svelte";

export function mount(el: HTMLElement, ctx: ModuleContext): MountHandle {
  const app = mountComponent(App, { target: el, props: { ctx } });
  return { unmount: () => unmount(app) };
}
