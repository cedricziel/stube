import {
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { build, type InlineConfig } from "vite";
import { stube, type StubeOptions } from "../src/index.ts";

export const FIXTURES = fileURLToPath(new URL("fixtures/", import.meta.url));

export interface Built {
  readonly dir: string;
  readonly files: string[];
  read(file: string): string;
  readonly bundle: Record<string, unknown>;
}

/**
 * Builds a module in a temporary root from `files` (path → content); a string is the content of
 * `src/index.ts`.
 */
export async function buildSource(
  files: string | Readonly<Record<string, string>>,
  options: StubeOptions,
  config: InlineConfig = {},
): Promise<Built> {
  const root = mkdtempSync(join(tmpdir(), "stube-src-"));
  const sources = typeof files === "string" ? { "src/index.ts": files } : files;
  for (const [path, content] of Object.entries(sources)) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), content);
  }
  return buildFixture(root, options, config);
}

/** Builds a fixture with the plugin into a fresh temporary directory. */
export async function buildFixture(
  fixture: string,
  options: StubeOptions,
  config: InlineConfig = {},
): Promise<Built> {
  const dir = mkdtempSync(join(tmpdir(), "stube-vite-"));
  await build({
    root: resolve(FIXTURES, fixture),
    configFile: false,
    logLevel: "silent",
    ...config,
    plugins: [stube(options)],
    build: { outDir: dir, ...config.build },
  });
  const read = (file: string): string => readFileSync(join(dir, file), "utf8");
  return {
    dir,
    files: readdirSync(dir).sort(),
    read,
    bundle: JSON.parse(read("stube-bundle.json")) as Record<string, unknown>,
  };
}
