import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    projects: [
      {
        test: {
          name: "node",
          include: ["web/**/test/**/*.test.ts"],
          // Component tests need a DOM and the Svelte compiler; they run in their own project.
          exclude: [
            "**/node_modules/**",
            "**/dist/**",
            "web/packages/ui/**",
            "web/system/**",
            "web/shell/test/browser/**",
            // Each module UI runs in its own project, with a DOM and the Svelte compiler.
            "server/crates/*/web/**",
          ],
          typecheck: {
            enabled: true,
            include: [
              "web/**/test/**/*.test-d.ts",
              "server/crates/*/web/test/**/*.test-d.ts",
            ],
            tsconfig: "tsconfig.json",
          },
        },
      },
      "web/packages/ui/vitest.config.ts",
      "web/system/vitest.config.ts",
      "server/crates/*/web/vitest.config.ts",
      "web/packages/ui/vitest.browser.config.ts",
      "web/system/vitest.browser.config.ts",
      "web/shell/vitest.browser.config.ts",
      "server/crates/stube-files/web/vitest.browser.config.ts",
      "server/crates/stube-photos/web/vitest.browser.config.ts",
      "clients/packages/stube_module/web/vitest.config.ts",
      "clients/packages/stube_module/web/vitest.e2e.config.ts",
    ],
  },
});
