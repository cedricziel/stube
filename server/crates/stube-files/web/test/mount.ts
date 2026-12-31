import type { ModuleContext, MountHandle } from "@stube/sdk";
import { mount as mountWindow } from "../src/index.ts";

/** Opens a window in English, which is there at once; German loads its texts first. */
export function mount(el: HTMLElement, ctx: ModuleContext): MountHandle {
  const handle = mountWindow(el, ctx);
  if (handle instanceof Promise)
    throw new Error("this window is not in English");
  return handle;
}
