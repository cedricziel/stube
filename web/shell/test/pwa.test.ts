import {
  existsSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { tokens } from "@stube/tokens";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type { OutputBundle, OutputOptions } from "vite";
import { webAppManifestPlugin } from "../vite/pwa.ts";
import type { WebAppManifest } from "../vite/pwa.ts";
import { buildShell, type BuiltShell } from "./build.ts";

const specifiersFile = join(
  mkdtempSync(join(tmpdir(), "stube-specifiers-")),
  "shared-specifiers.json",
);
let shell: BuiltShell;
const temporaryDirectories: string[] = [];

function temporaryMark(source?: Buffer): string {
  const directory = mkdtempSync(join(tmpdir(), "stube-pwa-mark-"));
  temporaryDirectories.push(directory);
  const path = join(directory, "stube-mark.svg");
  if (source) writeFileSync(path, source);
  return path;
}

interface TestPluginContext {
  emitFile(asset: {
    readonly type: "asset";
    readonly name?: string;
    readonly fileName?: string;
    readonly source: string | Uint8Array;
  }): string;
  getFileName(reference: string): string;
  error(message: string): never;
}

type GenerateBundleHandler = (
  this: TestPluginContext,
  options: OutputOptions,
  bundle: OutputBundle,
  isWrite: boolean,
) => void | Promise<void>;

async function runManifestGenerateBundle(
  markPath: string,
  emitFile: (asset: {
    readonly type: "asset";
    readonly name?: string;
    readonly fileName?: string;
    readonly source: string | Uint8Array;
  }) => string,
): Promise<void> {
  const plugin = webAppManifestPlugin(markPath);
  const hook = plugin.generateBundle;
  if (!hook) throw new Error("PWA manifest plugin has no generateBundle hook");
  const handler = (typeof hook === "function"
    ? hook
    : hook.handler) as unknown as GenerateBundleHandler;
  const context: TestPluginContext = {
    emitFile,
    getFileName: () => "assets/stube-mark.svg",
    error: (message) => {
      throw new Error(message);
    },
  };
  await handler.call(context, {} as OutputOptions, {} as OutputBundle, false);
}

afterEach(() => {
  for (const directory of temporaryDirectories.splice(0)) {
    rmSync(directory, { recursive: true, force: true });
  }
  vi.restoreAllMocks();
});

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

  it("copies_only_the_pinned_legacy_mark_before_emitting_assets", async () => {
    const mark = readFileSync(
      new URL("../../../docs/design/stube-mark.svg", import.meta.url),
    );
    const emitFile = vi.fn(() => "mark-reference");

    await runManifestGenerateBundle(temporaryMark(mark), emitFile);

    expect(emitFile).toHaveBeenCalledTimes(2);
    expect(emitFile.mock.calls[0]?.[0]).toMatchObject({
      type: "asset",
      name: "stube-mark.svg",
      source: mark,
    });
  });

  it("does_not_emit_assets_when_the_legacy_mark_is_changed", async () => {
    const mark = readFileSync(
      new URL("../../../docs/design/stube-mark.svg", import.meta.url),
    );
    const changedMark = Buffer.from(mark);
    changedMark[0] = changedMark.readUInt8(0) ^ 1;
    const emitFile = vi.fn(() => "mark-reference");

    await expect(
      runManifestGenerateBundle(temporaryMark(changedMark), emitFile),
    ).rejects.toThrow(/Legacy PWA mark digest mismatch/);
    expect(emitFile).not.toHaveBeenCalled();
  });

  it("does_not_emit_assets_when_the_legacy_mark_is_missing", async () => {
    const emitFile = vi.fn(() => "mark-reference");

    await expect(
      runManifestGenerateBundle(temporaryMark(), emitFile),
    ).rejects.toThrow(/Legacy PWA mark is missing or unreadable/);
    expect(emitFile).not.toHaveBeenCalled();
  });

  it("service_worker_is_at_the_root", () => {
    expect(existsSync(join(shell.dir, "sw.js"))).toBe(true);
    expect(shell.read("sw.js")).toContain("design D11");
  });
});
