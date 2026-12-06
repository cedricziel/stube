import { defineConfig } from "vite";
import { stube } from "@stube/vite-plugin";

export default defineConfig({
  plugins: [
    stube({
      id: "alpha",
      // Shared on purpose: alpha exercises the import-map runtime, beta the bundled one.
      windows: { multi: true, default_size: [640, 480], min_size: [320, 240] },
      accepts: ["beta/item"],
    }),
  ],
});
