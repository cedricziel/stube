import {
  CONTRACT_VERSION,
  type ModuleContext,
  type MountHandle,
} from "@stube/sdk";
import { translateWindow, type UiTexts } from "@stube/ui";
import { mount as mountComponent, unmount } from "svelte";
import Root from "./Root.svelte";
import { loadTexts } from "./texts/index.ts";

const major = (version: string): string => version.split(".")[0] ?? "";

export function mount(
  el: HTMLElement,
  ctx: ModuleContext,
): MountHandle | Promise<MountHandle> {
  if (major(ctx.contractVersion) !== major(CONTRACT_VERSION))
    throw new Error("unsupported host");
  el.style.blockSize = "100%";
  const show = (uiTexts?: UiTexts) => {
    const app = mountComponent(Root, { target: el, props: { ctx, uiTexts } });
    return { unmount: () => unmount(app) };
  };
  const german = translateWindow(el, ctx.session.locale, loadTexts);
  return german ? german.then(show) : show();
}
