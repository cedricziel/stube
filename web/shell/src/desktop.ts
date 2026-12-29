/**
 * Starts the desktop once boot succeeded. `main.ts` imports it while boot waits for the server,
 * so only boot counts against the initial-load budget (design D18).
 */
import { CONTRACT_VERSION } from "@stube/sdk";
import shared from "@stube/sdk/shared-specifiers.json";
import { loadUiTexts } from "@stube/ui";
import { mount, unmount } from "svelte";
import App from "./App.svelte";
import type { Booted } from "./boot/boot.ts";
import { inLanguage } from "./boot/names.ts";
import type { ShellTheme } from "./context/services.ts";
import { deviceLocale, localeFor } from "./context/locale.ts";
import { createShell } from "./context/shell.ts";
import { COMPACT_AREA, COMPACT_MEDIA } from "./desktop/compact.ts";
import { ManifestWatch } from "./desktop/updates.ts";
import { uuidv7 } from "./context/uuid.ts";
import { initialArea } from "./wm/index.ts";
import { importModule } from "./system.ts";
import { loadTexts } from "./texts/index.ts";

export async function startDesktop(
  target: HTMLElement,
  { session, manifest }: Booted,
  theme: ShellTheme,
  signal: AbortSignal,
): Promise<void> {
  const device = deviceLocale(navigator.languages);
  const locale = localeFor(session.language, device);
  const [language, uiTexts] = await Promise.all([
    loadTexts(locale),
    loadUiTexts(locale),
  ]);
  document.documentElement.lang = language;
  const booted = {
    session,
    manifest: language === "en" ? manifest : inLanguage(manifest, locale),
  };
  const shell = createShell(booted, {
    origin: location.origin,
    fetch: (input, init) => fetch(input, init),
    windowStorage: sessionStorage,
    deviceStorage: localStorage,
    compact: window.matchMedia(COMPACT_MEDIA).matches,
    theme,
    openPopup: (url) => window.open(url, "stube-sign-in", "popup"),
    onFocus: (cb) => {
      window.addEventListener("focus", cb);
      return () => {
        window.removeEventListener("focus", cb);
      };
    },
    channel: (name) => new BroadcastChannel(name),
    assign: (url) => {
      location.assign(url);
    },
    reload: () => {
      location.reload();
    },
    newId: () => `w_${uuidv7()}`,
    // A Structured Field string, as the server requires (RFC 9651 §3.3.3).
    newKey: () => `"${crypto.randomUUID()}"`,
    area: window.matchMedia(COMPACT_MEDIA).matches
      ? COMPACT_AREA
      : initialArea({ width: innerWidth, height: innerHeight }),
    locale: device,
    timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    document,
  });
  const desktop = await shell.loadDesktop();
  if (signal.aborted) return;
  const loaderOptions = {
    contract: CONTRACT_VERSION,
    svelte: shared.svelte,
    manifestSvelte: booted.manifest.runtime.svelte,
    importModule,
    // A build links the shell's stylesheets; `vite dev` injects `<style>` elements instead.
    sharedStyles: () =>
      document.querySelectorAll<HTMLLinkElement | HTMLStyleElement>(
        "link[rel=stylesheet], style",
      ),
  };
  // Before mounting, which starts keeping the URL on the focused window.
  const href = location.href;
  const apple = /Mac|iPhone|iPad|iPod/.test(navigator.platform);
  const view = mount(App, {
    target,
    props: { booted, shell, desktop, loaderOptions, uiTexts, apple },
  });
  signal.addEventListener(
    "abort",
    () => {
      void unmount(view);
    },
    { once: true },
  );
  new ManifestWatch({
    fetch: (input, init) => fetch(input, init),
    manifest: booted.manifest,
    windows: shell.windows,
    toasts: shell.toasts,
    // Like a household switch, reloading asks the windows' close guards first.
    reload: () => {
      void shell.windows.mayLeave().then((ok) => {
        if (ok) location.reload();
      });
    },
    document,
  }).start();
  // After mounting: opening an object may ask to sign in again, which needs the dialog.
  shell.openLocation(href).catch((error: unknown) => {
    console.error(error);
  });
}
