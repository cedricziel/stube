import { existsSync, mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { tokens } from "@stube/tokens";
import { beforeAll, describe, expect, it } from "vitest";
import type { WebAppManifest } from "../vite/pwa.ts";
import { buildShell, type BuiltShell } from "./build.ts";

const specifiersFile = join(
  mkdtempSync(join(tmpdir(), "stube-specifiers-")),
  "shared-specifiers.json",
);
let shell: BuiltShell;

beforeAll(async () => {
  shell = await buildShell({ specifiersFile });
}, 120_000);

describe("web app manifest", () => {
  it("manifest_scope_and_start_url_are_root", () => {
    const manifest = JSON.parse(
      shell.read("manifest.webmanifest"),
    ) as WebAppManifest;
    expect(manifest.start_url).toBe("/");
    expect(manifest.scope).toBe("/");
    expect(manifest.display).toBe("standalone");
    expect(manifest.theme_color).toBe(tokens.light.accent);
    expect(manifest.background_color).toBe(tokens.light.desktop);
    expect(shell.read("index.html")).toContain(
      '<link rel="manifest" href="/manifest.webmanifest"',
    );
  });

  it("icon_is_content_hashed_svg_mark", () => {
    const manifest = JSON.parse(
      shell.read("manifest.webmanifest"),
    ) as WebAppManifest;
    const [icon] = manifest.icons;
    expect(icon?.src).toMatch(/^\/assets\/stube-mark-[\w-]{8}\.svg$/);
    expect(icon?.type).toBe("image/svg+xml");
    const mark = readFileSync(
      new URL("../../../docs/design/stube-mark.svg", import.meta.url),
      "utf8",
    );
    expect(shell.read(icon?.src.slice(1) ?? "")).toBe(mark);
  });

  it("service_worker_is_at_the_root", () => {
    expect(existsSync(join(shell.dir, "sw.js"))).toBe(true);
    expect(shell.read("sw.js")).toContain("design D11");
  });
});
