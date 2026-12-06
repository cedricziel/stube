import type { ModuleContext, MountHandle } from "@stube/sdk";
import { type Component, mount, unmount } from "svelte";

/** Mounts a system app's root component, which takes the window's context as `ctx`. */
export function mountApp(
  component: Component<{ ctx: ModuleContext }>,
  el: HTMLElement,
  ctx: ModuleContext,
): MountHandle {
  // The shell leaves the container unsized; the frame fills the window body.
  el.style.blockSize = "100%";
  const app = mount(component, { target: el, props: { ctx } });
  return { unmount: () => unmount(app) };
}
