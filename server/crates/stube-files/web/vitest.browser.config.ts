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
  // What a page or a worker loads later. A package found during the run reloads the page under a test.
  optimizeDeps: {
    include: [
      "tesseract.js-core/tesseract-core-lstm.js",
      "mdast-util-from-markdown",
      "mdast-util-gfm",
      "micromark-extension-gfm",
      "@codemirror/commands",
      "@codemirror/lang-markdown",
      "@codemirror/language",
      "@codemirror/state",
      "@codemirror/view",
      "@lezer/markdown",
      "pdfjs-dist/legacy/build/pdf.mjs",
      "pdfjs-dist/legacy/build/pdf.renderer.mjs",
      "pdfjs-dist/legacy/build/pdf.worker.mjs",
    ],
  },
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
