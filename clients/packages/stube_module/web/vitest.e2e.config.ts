import { defineProject } from "vitest/config";

export default defineProject({
  test: {
    name: "module-host-page-e2e",
    environment: "node",
    include: ["e2e/**/*.test.ts"],
    testTimeout: 60_000,
  },
});
