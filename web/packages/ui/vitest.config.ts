import { svelte } from "@sveltejs/vite-plugin-svelte";
import { svelteTesting } from "@testing-library/svelte/vite";
import { defineProject } from "vitest/config";

export default defineProject({
  plugins: [svelte({ configFile: false }), svelteTesting()],
  test: {
    name: "ui",
    environment: "jsdom",
    include: ["test/**/*.test.ts"],
    // jsdom lacks `<dialog>` modality, `popover` and layout; those tests run in Chromium.
    exclude: ["test/browser/**"],
    setupFiles: ["test/setup.ts"],
  },
});
