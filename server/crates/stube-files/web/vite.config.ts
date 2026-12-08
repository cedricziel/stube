import { defineConfig } from "vite";
import { stube } from "@stube/vite-plugin";

export default defineConfig({
  plugins: [
    stube({
      id: "files",
      contract: "^1.1",
      windows: { multi: true, default_size: [880, 600], min_size: [360, 280] },
      accepts: ["files/file", "files/folder"],
    }),
  ],
});
