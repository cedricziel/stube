import { isAbsolute } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { build, type Rolldown } from "vite";

const ROOT = fileURLToPath(new URL("..", import.meta.url));
const FRAMEWORK =
  /^(svelte|react|react-dom|preact|vue|solid-js|lit|@angular\/)/;

describe("SDK build", () => {
  it("output_imports_no_framework", async () => {
    const result = await build({
      root: ROOT,
      configFile: false,
      logLevel: "silent",
      build: {
        write: false,
        lib: {
          entry: { index: "src/index.ts", testing: "src/testing.ts" },
          formats: ["es"],
        },
        // Keep every bare import visible in the output instead of bundling it.
        rolldownOptions: {
          external: (id) =>
            !id.startsWith(".") && !isAbsolute(id) && !id.startsWith("\0"),
        },
      },
    });
    const outputs = (
      Array.isArray(result) ? result : [result]
    ) as Rolldown.RolldownOutput[];
    const chunks = outputs
      .flatMap((output) => output.output)
      .filter((file): file is Rolldown.OutputChunk => file.type === "chunk");
    expect(
      chunks
        .filter((chunk) => chunk.isEntry)
        .map((chunk) => chunk.name)
        .sort(),
    ).toEqual(["index", "testing"]);
    const imports = chunks.flatMap((chunk) => [
      ...chunk.imports,
      ...chunk.dynamicImports,
    ]);
    expect(imports.filter((id) => FRAMEWORK.test(id))).toEqual([]);
  });
});
