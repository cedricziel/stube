import { svelte } from "@sveltejs/vite-plugin-svelte";
import { playwright } from "@vitest/browser-playwright";
import { defineProject } from "vitest/config";

export default defineProject({
  plugins: [svelte({ configFile: false })],
  test: {
    name: "system-browser",
    include: ["test/browser/**/*.test.ts"],
    setupFiles: ["test/browser/setup.ts"],
    browser: {
      enabled: true,
      headless: true,
      viewport: { width: 1280, height: 800 },
      provider: playwright(),
      instances: [{ browser: "chromium" }],
    },
  },
});
