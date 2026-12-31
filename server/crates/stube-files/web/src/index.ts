/** The Files bundle's entry (files design D21): one `mount` per window. */
import {
  CONTRACT_VERSION,
  type ModuleContext,
  type MountHandle,
} from "@stube/sdk";
import { translateWindow, type UiTexts } from "@stube/ui";
import { mount as mountComponent, unmount } from "svelte";
import Root from "./Root.svelte";
import type { WindowTexts } from "./texts/context.ts";
import { loadedTexts, loadTexts } from "./texts/index.ts";

const major = (version: string): string => version.split(".")[0] ?? "";

export function mount(
  el: HTMLElement,
  ctx: ModuleContext,
): MountHandle | Promise<MountHandle> {
  if (major(ctx.contractVersion) !== major(CONTRACT_VERSION))
    throw new Error("unsupported host");
  el.style.blockSize = "100%";
  const show = (texts: WindowTexts | null, uiTexts?: UiTexts) => {
    const app = mountComponent(Root, {
      target: el,
      props: { ctx, texts, uiTexts },
    });
    return { unmount: () => unmount(app) };
  };
  // Files is the other window of this bundle, and still in English.
  const german =
    ctx.module.id === "notes"
      ? translateWindow(el, ctx.session.locale, loadTexts)
      : null;
  return german
    ? german.then((uiTexts) => show(loadedTexts(), uiTexts))
    : show(null);
}
