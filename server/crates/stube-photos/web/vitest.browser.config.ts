import { svelte } from "@sveltejs/vite-plugin-svelte";
import { playwright } from "@vitest/browser-playwright";
import { defineProject } from "vitest/config";

export default defineProject({
  plugins: [svelte({ configFile: false })],
  test: {
    name: "photos-browser",
    include: ["tests/browser/**/*.test.ts"],
    setupFiles: ["tests/warm-album-page.ts"],
    browser: {
      enabled: true,
      headless: true,
      provider: playwright(),
      instances: [{ browser: "chromium" }],
    },
  },
});
