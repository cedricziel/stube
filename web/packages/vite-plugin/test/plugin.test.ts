import { describe, expect, it } from "vitest";
import { buildFixture } from "./build.ts";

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
});
