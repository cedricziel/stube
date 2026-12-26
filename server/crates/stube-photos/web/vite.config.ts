import { defineConfig } from "vite";
import { stube } from "@stube/vite-plugin";

export default defineConfig({
  plugins: [
    ...stube({
      id: "photos",
      windows: { multi: true, default_size: [880, 600], min_size: [360, 280] },
      // The frame was within 0.4 KB of the default. Code split off for lazy loading costs more than
      // it saves while the viewer and the timeline share modules with it.
      budget: 62_000,
    }),
  ],
});
