import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { resolve } from "node:path";
import { describe, expect, it } from "vitest";

const dist = resolve(import.meta.dirname, "../dist");

describe("Files web bundle", () => {
  it("files_bundle_declares_the_contract_that_reads_claims", () => {
    expect(existsSync(resolve(dist, "stube-bundle.json"))).toBe(true);
    const bundle = JSON.parse(
      readFileSync(resolve(dist, "stube-bundle.json"), "utf8"),
    ) as { id: string; contract: string };

    expect(bundle.id).toBe("files");
    // `/save` reads `Intent.uploads`, which web contract 1.3.0 added.
    expect(bundle.contract).toBe("^1.3");
  });

  it("the_pdf_reader_carries_nothing_that_runs_a_pdfs_code", () => {
    const files = readdirSync(dist, { recursive: true, encoding: "utf8" });
    const reader = files.filter((path) =>
      /(?:pdf\.worker|pdf\.drawing|PdfView)-[\w-]+\.js$/.test(path),
    );
    expect(reader).toHaveLength(3);
    for (const path of reader) {
      const code = readFileSync(resolve(dist, path), "utf8");
      expect(/\beval\(|new Function\(|quickjs-eval/i.test(code), path).toBe(
        false,
      );
    }
    const view = readFileSync(
      resolve(dist, reader.find((path) => path.includes("PdfView")) ?? ""),
      "utf8",
    );
    for (const owner of [
      "Apache License",
      "The PDFium Authors",
      "wasm/LICENSE_OPENJPEG",
      "Adobe",
    ])
      expect(view.includes(owner), owner).toBe(true);
    expect(files.filter((path) => /sandbox|quickjs/i.test(path))).toEqual([]);
  });

  it("files_bundle_stays_within_the_size_the_server_accepts", () => {
    // `MAX_BUNDLE_BYTES` in stube-web: the server refuses to start above it.
    const total = readdirSync(dist, { recursive: true, encoding: "utf8" })
      .filter((path) => path !== "stube-bundle.json")
      .map((path) => statSync(resolve(dist, path)))
      .reduce((sum, file) => sum + (file.isFile() ? file.size : 0), 0);

    expect(total).toBeLessThanOrEqual(16 * 1024 * 1024);
  });
});
