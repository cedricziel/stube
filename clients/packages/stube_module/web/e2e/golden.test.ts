import { readFileSync } from "node:fs";
import { expect, it } from "vitest";
import { renderHostPage } from "./render-host-page.ts";

it("renders the page the Dart HostPage renders", () => {
  // The inputs of `host_page_matches_the_golden_the_browser_tests_render` in `host_page_test.dart`.
  const { html, policy } = renderHostPage({
    bridge: "/*bridge*/",
    importMap: { svelte: "/assets/rt/svelte-abc.js" },
    config: {
      contractVersion: "1.2.0",
      module: { id: "files", version: "0.1.0" },
      bundle: { entry: "/ui/modules/files/index.js", css: ["/ui/modules/files/index.css"], contract: "^1.1" },
      route: "/",
      theme: { scheme: "light", contrast: "normal", reducedMotion: false },
    },
  });
  expect(html).toBe(readFileSync(new URL("../../test/fixtures/host_page.golden.html", import.meta.url), "utf8"));
  expect(policy).toContain("script-src 'self' 'sha256-");
});
