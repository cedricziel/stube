import { defineConfig } from "vite";
import { stube } from "@stube/vite-plugin";

export default defineConfig({
  plugins: [
    stube({
      id: "contacts",
      contract: "^1.3",
      windows: { multi: false, default_size: [480, 600], min_size: [300, 280] },
    }),
  ],
});
