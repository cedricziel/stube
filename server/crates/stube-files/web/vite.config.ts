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

/**
 * Vite resolves a worker's packages as a page's. This one, which the Markdown parser reads `&uuml;`
 * with, then asks for a `document`, so its other build is taken.
 */
function entitiesWithoutPage(): Plugin {
  return {
    name: "files-entities-without-page",
    enforce: "pre",
    async resolveId(id, importer) {
      if (id !== "decode-named-character-reference") return null;
      const found = await this.resolve(id, importer, { skipSelf: true });
      return found && { ...found, id: found.id.replace("index.dom.js", "index.js") };
    },
  };
}

export default defineConfig({
  worker: { plugins: () => [compressOcr(), entitiesWithoutPage()] },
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
