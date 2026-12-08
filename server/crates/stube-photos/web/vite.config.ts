import { defineConfig } from "vite";
import { stube } from "@stube/vite-plugin";

export default defineConfig({
  plugins: [
    ...stube({
      id: "photos",
      windows: { multi: true, default_size: [880, 600], min_size: [360, 280] },
    }),
  ],
});
