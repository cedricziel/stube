/** The Photos module entry point. */
import {
  CONTRACT_VERSION,
  type ModuleContext,
  type MountHandle,
} from "@stube/sdk";
import { mount as mountComponent, unmount } from "svelte";
import LinkPhoto from "./LinkPhoto.svelte";
import { linkTexts } from "./link-texts.ts";
import Root from "./Root.svelte";

const major = (version: string): string => version.split(".")[0] ?? "";

export function mount(element: HTMLElement, ctx: ModuleContext): MountHandle {
  if (major(ctx.contractVersion) !== major(CONTRACT_VERSION))
    throw new Error("unsupported host");
  element.style.blockSize = "100%";
  // A link's visitor gets the one photo, never the library.
  const link = ctx.session.kind === "link";
  ctx.window.setTitle(link ? linkTexts(ctx.session.locale).photo : "Photos");
  const app = mountComponent(link ? LinkPhoto : Root, {
    target: element,
    props: { ctx },
  });
  return { unmount: () => unmount(app) };
}
