import "@stube/tokens/tokens.css";
import "./shell.css";
import { mount } from "svelte";
import App from "./App.svelte";
import BootFailed from "./BootFailed.svelte";
import { boot } from "./boot/boot.ts";
import { createShell } from "./context/shell.ts";
import { uuidv7 } from "./context/uuid.ts";
import { browserSupported } from "./unsupported.ts";

async function start(target: HTMLElement): Promise<void> {
  try {
    const booted = await boot({
      fetch: (input, init) => fetch(input, init),
      location,
      storage: sessionStorage,
      now: Date.now,
    });
    if (!booted) return;
    const shell = createShell(booted, {
      fetch: (input, init) => fetch(input, init),
      matchMedia: (query) => window.matchMedia(query),
      openPopup: (url) => window.open(url, "stube-sign-in", "popup"),
      channel: (name) => new BroadcastChannel(name),
      assign: (url) => {
        location.assign(url);
      },
      newId: () => `w_${uuidv7()}`,
      newKey: () => crypto.randomUUID(),
      area: { width: innerWidth, height: innerHeight },
      locale: navigator.language,
      timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    });
    mount(App, { target, props: { booted, shell } });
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
