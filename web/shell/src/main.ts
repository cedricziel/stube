import "@stube/tokens/tokens.css";
import "./shell.css";
import { mount } from "svelte";
import App from "./App.svelte";
import BootFailed from "./BootFailed.svelte";
import { boot } from "./boot/boot.ts";
import { browserSupported } from "./unsupported.ts";

async function start(target: HTMLElement): Promise<void> {
  try {
    const booted = await boot({
      fetch: (input, init) => fetch(input, init),
      location,
      storage: sessionStorage,
      now: Date.now,
    });
    if (booted) mount(App, { target, props: { booted } });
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
