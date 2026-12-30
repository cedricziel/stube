import { defineConfig } from "vite";
import { stube } from "@stube/vite-plugin";

export default defineConfig({
  plugins: [
    stube({
      id: "contacts",
      contract: "^1.3",
      windows: { multi: false, default_size: [900, 640], min_size: [320, 280] },
    }),
  ],
});
