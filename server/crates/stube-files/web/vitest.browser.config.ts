import { svelte } from "@sveltejs/vite-plugin-svelte";
import { playwright } from "@vitest/browser-playwright";
import { defineProject } from "vitest/config";

export default defineProject({
  plugins: [svelte({ configFile: false })],
  optimizeDeps: { include: ["tesseract.js-core/tesseract-core-lstm.wasm.js"] },
  test: {
    name: "files-browser",
    include: ["tests/browser/**/*.test.ts"],
    browser: {
      enabled: true,
      headless: true,
      provider: playwright(),
      instances: [{ browser: "chromium" }],
    },
  },
});
