import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    include: [
      "web/**/test/**/*.test.ts",
      "server/crates/*/web/test/**/*.test.ts",
    ],
    exclude: ["**/node_modules/**", "**/dist/**"],
    typecheck: {
      enabled: true,
      include: [
        "web/**/test/**/*.test-d.ts",
        "server/crates/*/web/test/**/*.test-d.ts",
      ],
      tsconfig: "tsconfig.json",
    },
  },
});
