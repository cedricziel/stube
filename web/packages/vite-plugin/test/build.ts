import { mkdtempSync, readdirSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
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

/** Builds a fixture with the plugin into a fresh temporary directory. */
export async function buildFixture(
  fixture: string,
  options: StubeOptions,
  config: InlineConfig = {},
): Promise<Built> {
  const dir = mkdtempSync(join(tmpdir(), "stube-vite-"));
  await build({
    root: join(FIXTURES, fixture),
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
