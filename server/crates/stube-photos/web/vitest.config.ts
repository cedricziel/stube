import { svelte } from "@sveltejs/vite-plugin-svelte";
import { svelteTesting } from "@testing-library/svelte/vite";
import { defineProject } from "vitest/config";

export default defineProject({
  plugins: [svelte({ configFile: false }), svelteTesting()],
  test: {
    name: "photos",
    environment: "jsdom",
    include: ["tests/*.test.ts"],
    setupFiles: ["tests/no-resize.ts", "tests/warm-parts.ts"],
  },
});
