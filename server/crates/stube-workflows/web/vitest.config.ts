import { svelte } from "@sveltejs/vite-plugin-svelte";
import { playwright } from "@vitest/browser-playwright";
import { defineProject } from "vitest/config";

export default defineProject({
  plugins: [svelte({ configFile: false })],
  test: {
    name: "workflows",
    include: ["test/**/*.test.ts"],
    browser: {
      enabled: true,
      headless: true,
      viewport: { width: 390, height: 844 },
      provider: playwright(),
      instances: [{ browser: "chromium" }],
    },
  },
});
