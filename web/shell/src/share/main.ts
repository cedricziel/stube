/** The share page (design D27): what `/s/` loads for somebody who was sent a link. */
import "@stube/tokens/tokens.css";
import "@stube/tokens/typography.css";
import "@stube/tokens/fonts.css";
import "../shell.css";
import { mount } from "svelte";
import {
  reflectTextSize,
  reflectTheme,
  shellTheme,
} from "../context/services.ts";
import GuestPage from "../GuestPage.svelte";
import { browserSupported } from "../unsupported.ts";

const unsupported = document.getElementById("unsupported");
const target = document.getElementById("app");
if (browserSupported(HTMLScriptElement) && target) {
  unsupported?.remove();
  const theme = shellTheme((query) => window.matchMedia(query));
  reflectTheme(theme.state, document.documentElement);
  reflectTextSize(document.documentElement);
  // The link's secret stays in memory: it leaves the address bar and the history.
  const secret = location.hash.slice(1);
  history.replaceState(null, "", location.pathname);
  mount(GuestPage, { target, props: { initial: secret } });
} else {
  unsupported?.classList.add("shown");
}
