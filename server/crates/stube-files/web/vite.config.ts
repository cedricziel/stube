import { readFileSync } from "node:fs";
import { gunzipSync, gzipSync } from "node:zlib";
import { defineConfig, type Plugin } from "vite";
import { stube } from "@stube/vite-plugin";

/**
 * The server caps a bundle at 8 MiB and the inlined OCR language data ships loosely compressed,
 * so it is compressed again, without loss.
 */
function recompressOcrData(): Plugin {
  return {
    name: "files-recompress-ocr-data",
    enforce: "pre",
    load(id) {
      const [path = "", query] = id.split("?");
      if (!path.endsWith(".traineddata.gz") || !query?.includes("inline")) return null;
      const data = gzipSync(gunzipSync(readFileSync(path)), { level: 9 });
      return `export default "data:application/gzip;base64,${data.toString("base64")}"`;
    },
  };
}

export default defineConfig({
  worker: { plugins: () => [recompressOcrData()] },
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
