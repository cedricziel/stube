import { describe, expect, it } from "vitest";
import { buildFixture, buildSource } from "./build.ts";

describe("@stube/vite-plugin", () => {
  it("writes_bundle_metadata", async () => {
    const built = await buildFixture("shared-module", {
      id: "files",
      windows: { multi: true, default_size: [880, 600], min_size: [360, 280] },
      accepts: ["files/file", "files/folder"],
    });
    const { bundle } = built;
    expect(bundle).toMatchObject({
      id: "files",
      contract: "^1",
      runtime: { mode: "shared" },
      windows: { multi: true, default_size: [880, 600], min_size: [360, 280] },
      backgrounds: [],
      accepts: ["files/file", "files/folder"],
    });
    expect(bundle["entry"]).toMatch(/^index-[\w-]{8,}\.js$/);
    expect(bundle["files"]).toEqual(
      built.files.filter((f) => f !== "stube-bundle.json"),
    );
    expect(bundle["files"]).toContain(bundle["entry"]);
    expect(built.read(bundle["entry"] as string)).toMatch(
      /^import .* from "svelte\/internal\/client";/m,
    );
  });

  it("emits_component_css_as_file", async () => {
    const built = await buildFixture("shared-module", { id: "files" });
    const css = built.bundle["css"] as string[];
    expect(css).toHaveLength(1);
    expect(css[0]).toMatch(/^[\w-]+-[\w-]{8,}\.css$/);
    expect(built.read(css[0] ?? "")).toMatch(/\.counter\.svelte-[\w]+ ?\{/);
    const entry = built.read(built.bundle["entry"] as string);
    expect(entry).not.toContain(".counter");
    expect(entry).not.toContain("document.head");
  });

  it("lists_only_files_that_are_written", async () => {
    const built = await buildSource(
      {
        "src/index.ts": 'export const mount = () => import("./print.css");',
        "src/print.css": ".page { margin: 0; }",
      },
      { id: "files" },
    );
    expect(built.bundle["files"]).toEqual(
      built.files.filter((f) => f !== "stube-bundle.json"),
    );
  });

  it("refuses_files_the_server_does_not_serve", async () => {
    await expect(
      buildFixture(
        "shared-module",
        { id: "files" },
        { build: { sourcemap: true } },
      ),
    ).rejects.toThrow(/index-[\w-]+\.js\.map: the server serves only/);
  });

  it("resolves_emitted_assets_next_to_the_module", async () => {
    // The shell serves a module under `/ui/modules/<id>/`, so a worker or asset URL must be
    // relative to the importing chunk, never to the origin's root.
    const built = await buildSource(
      {
        "src/index.ts":
          'export const start = () => new Worker(new URL("./work.ts", import.meta.url), { type: "module" });',
        "src/work.ts": "postMessage(1);",
      },
      { id: "files" },
    );
    const worker = (built.bundle["files"] as string[]).find((f) =>
      /work-[\w-]+\.js$/.test(f),
    );
    expect(worker).toBeDefined();
    const entry = built.read(built.bundle["entry"] as string);
    expect(entry).toContain(`new URL("${worker ?? ""}", import.meta.url)`);
  });
});
