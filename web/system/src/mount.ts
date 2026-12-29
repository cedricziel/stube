import type { ModuleContext, MountHandle } from "@stube/sdk";
import { loadUiTexts, type UiTexts } from "@stube/ui";
import { type Component, mount, unmount } from "svelte";
import { loadTexts } from "./texts/index.ts";

/** Mounts a system app's root component, which takes the window's context as `ctx`. */
export function mountApp<P extends { uiTexts?: UiTexts }>(
  component: Component<{ ctx: ModuleContext } & P>,
  el: HTMLElement,
  ctx: ModuleContext,
  props = {} as P,
): MountHandle {
  // The shell leaves the container unsized; the frame fills the window body.
  el.style.blockSize = "100%";
  const app = mount(component, { target: el, props: { ctx, ...props } });
  return { unmount: () => unmount(app) };
}

/**
 * `mountApp` for an app that is translated: German loads before it shows, and its root component
 * provides `uiTexts`. English mounts at once. `loadOwn` loads a catalogue of the app's own.
 */
export function mountTranslated(
  component: Component<{ ctx: ModuleContext; uiTexts?: UiTexts }>,
  el: HTMLElement,
  ctx: ModuleContext,
  loadOwn: typeof loadTexts = () => null,
): MountHandle | Promise<MountHandle> {
  const { locale } = ctx.session;
  const german = loadTexts(locale);
  const own = loadOwn(locale);
  if (!german) return mountApp(component, el, ctx);
  return Promise.all([loadUiTexts(locale), german, own]).then(([uiTexts]) => {
    // The desktop marks every app as English.
    el.lang = "de";
    return mountApp(component, el, ctx, { uiTexts });
  });
}
