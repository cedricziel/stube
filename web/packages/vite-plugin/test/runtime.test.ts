import { describe, expect, it } from "vitest";
import {
  generateSharedSpecifiers,
  ROOT,
  sharedSpecifiers,
} from "../src/shared.ts";
import { buildFixture, buildSource } from "./build.ts";

const imports = (code: string): string[] =>
  [...code.matchAll(/^import .*?"([^"]+)";$/gm)].map(([, id]) => id ?? "");

describe("runtime modes", () => {
  it("shared_mode_keeps_bare_svelte_imports", async () => {
    const built = await buildFixture("shared-module", { id: "files" });
    const entry = built.read(built.bundle["entry"] as string);
    expect(imports(entry)).toEqual(
      expect.arrayContaining([
        "svelte",
        "svelte/internal/client",
        "@stube/sdk",
      ]),
    );
    expect(built.bundle["runtime"]).toEqual({
      mode: "shared",
      svelte: sharedSpecifiers().svelte,
    });
  });

  it("bundled_mode_externalises_only_sdk", async () => {
    const built = await buildFixture("shared-module", {
      id: "files",
      runtime: "bundled",
    });
    const code = built.files
      .filter((file) => file.endsWith(".js"))
      .map((file) => built.read(file))
      .join("\n");
    expect(imports(code).filter((id) => !id.startsWith("./"))).toEqual([
      "@stube/sdk",
    ]);
    expect(built.bundle["runtime"]).toEqual({ mode: "bundled" });
  });

  it("api_client_is_bundled_and_shares_the_sdk", async () => {
    const built = await buildSource(
      `export { createApiClient as mount } from "${ROOT}web/packages/sdk/src/client.ts";`,
      { id: "files" },
    );
    const entry = built.read(built.bundle["entry"] as string);
    expect(imports(entry)).toEqual(["@stube/sdk"]);
  });

  it("rejects_shell_import", async () => {
    await expect(
      buildSource(`import "${ROOT}web/shell/src/desktop.ts";`, { id: "files" }),
    ).rejects.toThrow(/imports shell source .*web\/shell\/src\/desktop\.ts/);
    await expect(
      buildSource(`import "@stube/shell";`, { id: "files" }),
    ).rejects.toThrow(/imports shell source @stube\/shell/);
  });

  it("rejects_shell_import_through_a_resolver", async () => {
    await expect(
      buildSource(
        {
          "package.json": JSON.stringify({
            imports: { "#shell/*": "./shell/*" },
          }),
          "shell/desktop.ts": "export const desktop = 1;",
          "src/index.ts":
            'export { desktop as mount } from "#shell/desktop.ts";',
        },
        { id: "files", shellDir: "shell" },
      ),
    ).rejects.toThrow(/imports shell source .*shell[\\/]desktop\.ts/);
  });

  it("rejects_server_urls", async () => {
    await expect(
      buildSource(`import "/ui/modules/photos/index-1234.js";`, {
        id: "files",
      }),
    ).rejects.toThrow(/\/ui\/modules\/photos\/index-1234\.js: .*server URL/);
  });

  it("rejects_unmapped_svelte_subpath", async () => {
    await expect(
      buildSource(`import "svelte/compiler"; export const mount = 1;`, {
        id: "files",
      }),
    ).rejects.toThrow(/svelte\/compiler is not in the shell's import map/);
  });

  it("fails_on_svelte_version_drift", async () => {
    const { svelte } = sharedSpecifiers();
    await expect(
      buildFixture("shared-module", {
        id: "files",
        shared: { ...sharedSpecifiers(), svelte: "5.0.0" },
      }),
    ).rejects.toThrow(
      `builds with Svelte ${svelte}, but the shared runtime needs the shell's Svelte 5.0.0`,
    );
  });
});

describe("shared-specifiers.json", () => {
  it("is_fresh_from_svelte_exports", () => {
    const generated = generateSharedSpecifiers();
    expect(sharedSpecifiers()).toEqual(generated);
    expect(generated.specifiers).toEqual(
      expect.arrayContaining([
        "svelte/internal/client",
        "svelte/store",
        "@stube/ui",
      ]),
    );
    expect(generated.specifiers).not.toContain("svelte/compiler");
  });
});
