import { readFileSync } from "node:fs";
import { gunzipSync, gzipSync } from "node:zlib";
import { defineConfig, type Plugin } from "vite";
import { stube } from "@stube/vite-plugin";

/**
 * The server caps a bundle at 8 MiB. The inlined OCR program ships uncompressed and its language data
 * loosely compressed, so both are compressed here, without loss.
 */
function compressOcr(): Plugin {
  return {
    name: "files-compress-ocr",
    enforce: "pre",
    load(id) {
      const [path = "", query] = id.split("?");
      if (!/\.(?:traineddata\.gz|wasm)$/.test(path) || !query?.includes("inline")) return null;
      const file = readFileSync(path);
      const data = gzipSync(path.endsWith(".gz") ? gunzipSync(file) : file, { level: 9 });
      return `export default "data:application/gzip;base64,${data.toString("base64")}"`;
    },
  };
}

export default defineConfig({
  worker: { plugins: () => [compressOcr()] },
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
