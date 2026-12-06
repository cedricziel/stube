import { defineConfig } from "vite";
import { stube } from "@stube/vite-plugin";

export default defineConfig({
  plugins: [
    stube({
      id: "beta",
      // Plain DOM: no framework runtime, only @stube/sdk from the import map.
      runtime: "bundled",
      windows: { multi: false, default_size: [480, 360] },
      backgrounds: [
        {
          id: "player",
          slot: "mini-player",
          title: "Beta player",
          autostart: false,
        },
      ],
      accepts: ["alpha/item"],
    }),
  ],
});
