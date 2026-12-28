import { defineConfig } from "vite";
import { stube } from "@stube/vite-plugin";

export default defineConfig({
  // The server counts all emitted files, including lazy ZIP chunks and the OCR worker.
  // Annotations such as `@__PURE__` only serve a later bundler; licence comments stay.
  build: { rolldownOptions: { output: { minify: true, comments: { annotation: false } } } },
  plugins: [
    stube({
      id: "files",
      contract: "^1.3",
      windows: { multi: true, default_size: [880, 600], min_size: [360, 280] },
      accepts: ["files/file", "files/folder"],
    }),
  ],
});
