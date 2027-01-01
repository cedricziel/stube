import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { gunzipSync, gzipSync } from "node:zlib";
import { defineConfig, type Plugin } from "vite";
import { stube } from "@stube/vite-plugin";

/**
 * The server caps a bundle at 16 MiB. Inlined programs, fonts and character maps ship uncompressed and
 * the OCR language data loosely compressed, so all are compressed here, without loss.
 */
function compressInlined(): Plugin {
  return {
    name: "files-compress-inlined",
    enforce: "pre",
    load(id) {
      const [path = "", query] = id.split("?");
      if (
        !/\.(?:traineddata\.gz|wasm|pfb|bcmap)$/.test(path) ||
        !query?.includes("inline")
      )
        return null;
      const file = readFileSync(path);
      const data = gzipSync(path.endsWith(".gz") ? gunzipSync(file) : file, {
        level: 9,
      });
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
      return (
        found && { ...found, id: found.id.replace("index.dom.js", "index.js") }
      );
    },
  };
}

/**
 * PDF.js without what Files never runs: XFA forms, page editing and the global object. It also turns
 * a function written in a PDF into a WebAssembly program where it can; its other reader is taken.
 * It asks `pdf.limits.ts` about the lists of steps it runs inside a page.
 * A version of PDF.js that reads differently here stops the build.
 */
function smallerPdf(): Plugin {
  const limits = JSON.stringify(
    fileURLToPath(new URL("src/pdf.limits.ts", import.meta.url)),
  );
  const draws = [
    "if (!operationsFilter || operationsFilter(i, operatorList)) {",
    "if (countStep(this, !continueCallback, OPS, fnArray[i], argsArray[i]) && (!operationsFilter || operationsFilter(i, operatorList))) {",
  ] as const;
  const changes: Record<
    string,
    readonly (readonly [string | RegExp, string])[]
  > = {
    "pdf.mjs": [[/^globalThis\.pdfjsLib = \{[^}]*\};$/m, ""], draws],
    "pdf.renderer.mjs": [draws],
    "pdf.worker.mjs": [
      ["data ? new XFAFactory(data) : null", "null"],
      ['XFAFactory.getRichTextAsHtml(dict.get("RC"))', "null"],
      ['XFAFactory.getRichTextAsHtml(parentItem.get("RC"))', "null"],
      ["if (factory.useWasm) {", "if (false) {"],
      ["new PDFEditor()", "null"],
      [
        "operation.args = null;",
        "if (endsHere(task, operatorList)) return resolve();\noperation.args = null;",
      ],
    ],
  };
  return {
    name: "files-smaller-pdf",
    transform(code, id) {
      const file = /\/pdfjs-dist\/legacy\/build\/([\w.]+)$/.exec(id)?.[1];
      if (!file) return null;
      for (const [from, to] of changes[file] ?? []) {
        if (code.split(from).length !== 2)
          this.error(`PDF.js changed: ${String(from)}`);
        code = code.replace(from, to);
      }
      const asks = file === "pdf.worker.mjs" ? "endsHere" : "countStep";
      return { code: `import { ${asks} } from ${limits};\n${code}`, map: null };
    },
    // The build drops the header of PDF.js, and its decoders, fonts and maps come as data.
    generateBundle(_, bundle) {
      const view = Object.values(bundle).find(
        (file) => file.type === "chunk" && file.name === "PdfView",
      );
      if (view?.type !== "chunk") return;
      const at = new URL("node_modules/pdfjs-dist/", import.meta.url);
      const texts = [
        "LICENSE",
        "wasm/LICENSE_JBIG2",
        "wasm/LICENSE_OPENJPEG",
        "standard_fonts/LICENSE_FOXIT",
        "cmaps/LICENSE",
      ].map(
        (path) =>
          `${path}\n${readFileSync(new URL(path, at), "utf8").replaceAll("*/", "* /")}`,
      );
      view.code = `/*! PDF.js (pdfjs-dist), changed by Stube.\n${texts.join("\n\n")}*/\n${view.code}`;
    },
  };
}

export default defineConfig({
  worker: {
    plugins: () => [compressInlined(), entitiesWithoutPage(), smallerPdf()],
  },
  // The server counts all emitted files, including lazy ZIP chunks and the OCR worker.
  // Annotations such as `@__PURE__` only serve a later bundler; licence comments stay.
  build: {
    rolldownOptions: {
      output: { minify: true, comments: { annotation: false } },
    },
  },
  plugins: [
    compressInlined(),
    smallerPdf(),
    stube({
      id: "files",
      contract: "^1.3",
      windows: { multi: true, default_size: [880, 600], min_size: [360, 280] },
      accepts: ["files/file", "files/folder"],
    }),
  ],
});
