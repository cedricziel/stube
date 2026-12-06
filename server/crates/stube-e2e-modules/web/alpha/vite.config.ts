import { defineConfig } from "vite";
import { stube } from "@stube/vite-plugin";

export default defineConfig({
  plugins: [
    stube({
      id: "alpha",
      windows: { multi: true, default_size: [640, 480], min_size: [320, 240] },
      accepts: ["beta/item"],
    }),
  ],
});
