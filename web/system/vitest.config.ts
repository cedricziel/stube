import { svelte } from "@sveltejs/vite-plugin-svelte";
import { svelteTesting } from "@testing-library/svelte/vite";
import { defineProject } from "vitest/config";

export default defineProject({
  plugins: [svelte({ configFile: false }), svelteTesting()],
  test: {
    name: "system",
    environment: "jsdom",
    include: ["test/**/*.test.ts"],
    // jsdom lacks layout and the browser-only APIs some screens use; those tests run in Chromium.
    exclude: ["test/browser/**"],
    setupFiles: ["test/setup.ts"],
  },
});
