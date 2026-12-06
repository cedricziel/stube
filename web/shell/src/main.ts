import "@stube/tokens/tokens.css";
import "./shell.css";
import { mount } from "svelte";
import App from "./App.svelte";
import { browserSupported } from "./unsupported.ts";

const unsupported = document.getElementById("unsupported");
const app = document.getElementById("app");
if (browserSupported(HTMLScriptElement) && app) {
  unsupported?.remove();
  mount(App, { target: app });
} else {
  unsupported?.classList.add("shown");
}
