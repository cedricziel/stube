import { defineConfig } from "vite";
import { stube } from "@stube/vite-plugin";

export default defineConfig({
  plugins: [
    stube({
      id: "calendar",
      contract: "^1.3",
      windows: { multi: false, default_size: [960, 720], min_size: [300, 280] },
    }),
  ],
});
