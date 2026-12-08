/** The Photos module entry point. */
import {
  CONTRACT_VERSION,
  type ModuleContext,
  type MountHandle,
} from "@stube/sdk";
import { mount as mountComponent, unmount } from "svelte";
import Root from "./Root.svelte";

const major = (version: string): string => version.split(".")[0] ?? "";

export function mount(element: HTMLElement, ctx: ModuleContext): MountHandle {
  if (major(ctx.contractVersion) !== major(CONTRACT_VERSION))
    throw new Error("unsupported host");
  ctx.window.setTitle("Photos");
  element.style.blockSize = "100%";
  const app = mountComponent(Root, { target: element, props: { ctx } });
  return { unmount: () => unmount(app) };
}
