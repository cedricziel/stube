import { svelte } from "@sveltejs/vite-plugin-svelte";
import { playwright } from "@vitest/browser-playwright";
import { createRequire } from "node:module";
import { defineProject } from "vitest/config";

const entities = createRequire(
  createRequire(import.meta.url).resolve("mdast-util-from-markdown"),
).resolve("decode-named-character-reference");

export default defineProject({
  plugins: [svelte({ configFile: false })],
  // As in `vite.config.ts`: the page's build of it asks a worker for a `document`.
  resolve: { alias: { "decode-named-character-reference": entities } },
  optimizeDeps: { include: ["tesseract.js-core/tesseract-core-lstm.js"] },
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
