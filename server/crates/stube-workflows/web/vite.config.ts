import { defineConfig } from "vite";
import { stube } from "@stube/vite-plugin";

export default defineConfig({
  plugins: [
    stube({
      id: "workflows",
      contract: "^1.5",
      windows: { multi: false, default_size: [960, 720], min_size: [300, 280] },
    }),
  ],
});
