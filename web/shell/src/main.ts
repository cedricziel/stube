import "@stube/tokens/tokens.css";
import "@stube/tokens/fonts.css";
import "./shell.css";
import { mount } from "svelte";
import BootFailed from "./BootFailed.svelte";
import { reflectTheme, shellTheme } from "./context/services.ts";
import { browserSupported } from "./unsupported.ts";
import { watchSession } from "./context/session-change.ts";

async function start(target: HTMLElement): Promise<void> {
  // Before boot, so the boot error page follows the system settings too.
  const theme = shellTheme((query) => window.matchMedia(query));
  reflectTheme(theme.state, document.documentElement);
  if (location.pathname === "/s/") {
    const secret = location.hash.slice(1);
    history.replaceState(null, "", "/s/");
    const { default: GuestPage } = await import("./GuestPage.svelte");
    mount(GuestPage, { target, props: { initial: secret } });
    return;
  }
  const session = new AbortController();
  watchSession(window, () => {
    document.documentElement.hidden = true;
    session.abort();
    location.replace("/");
  });
  try {
    const [booted, { startDesktop }] = await Promise.all([
      import("./boot/boot.ts").then(({ boot }) =>
        boot({
          fetch: (input, init) => fetch(input, init),
          location,
          storage: sessionStorage,
          windowStorage: sessionStorage,
          now: Date.now,
        }),
      ),
      import("./desktop.ts"),
    ]);
    if (booted && !session.signal.aborted)
      await startDesktop(target, booted, theme, session.signal);
  } catch (error) {
    console.error(error);
    mount(BootFailed, { target });
  }
}

const unsupported = document.getElementById("unsupported");
const app = document.getElementById("app");
if (browserSupported(HTMLScriptElement) && app) {
  unsupported?.remove();
  void start(app);
} else {
  unsupported?.classList.add("shown");
}
