/** The Photos module entry point. */
import {
  CONTRACT_VERSION,
  type ModuleContext,
  type MountHandle,
} from "@stube/sdk";
import { translateWindow, type UiTexts } from "@stube/ui";
import { mount as mountComponent, unmount } from "svelte";
import LinkPhoto from "./LinkPhoto.svelte";
import { LINK_SHARE } from "./link-share.ts";
import { linkTexts } from "./link-texts.ts";
import Root from "./Root.svelte";
import { loadTexts, pageTexts, PHOTOS_TEXTS } from "./texts/index.ts";

const major = (version: string): string => version.split(".")[0] ?? "";

export function mount(element: HTMLElement, ctx: ModuleContext): MountHandle {
  if (major(ctx.contractVersion) !== major(CONTRACT_VERSION))
    throw new Error("unsupported host");
  element.style.blockSize = "100%";
  // The visitor of a link to one photo gets that photo, never the library.
  const link =
    ctx.session.kind === "link" &&
    ctx.intent?.objects?.[0]?.id.startsWith("stube:photos:asset:") === true;
  let app: ReturnType<typeof mountComponent> | undefined;
  let closed = false;
  const show = (uiTexts?: UiTexts) => {
    if (closed) return;
    const texts = pageTexts();
    ctx.window.setTitle(link ? linkTexts(ctx.session.locale).photo : texts.timeline.photos);
    app = mountComponent(link ? LinkPhoto : Root, {
      target: element,
      props: { ctx, uiTexts },
      context: new Map<symbol, unknown>([
        [LINK_SHARE, ctx],
        [PHOTOS_TEXTS, texts],
      ]),
    });
  };
  // A link window brings its own words. German that does not arrive leaves the window English.
  const german = link ? null : translateWindow(element, ctx.session.locale, loadTexts);
  if (german) void german.then(show, () => { show(); });
  else show();
  return {
    unmount: () => {
      closed = true;
      return app && unmount(app);
    },
  };
}
