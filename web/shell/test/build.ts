import { mkdtempSync, readdirSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { build } from "vite";
import { vi } from "vitest";
import { shellConfig, type ShellBuildOptions } from "../vite/config.ts";

export interface BuiltShell {
  readonly dir: string;
  read(file: string): string;
  /** Every file under `assets/rt/`. */
  readonly runtimeFiles: readonly string[];
}

/** Builds the shell into a fresh temporary directory. */
export async function buildShell(
  options: ShellBuildOptions = {},
): Promise<BuiltShell> {
  const dir = mkdtempSync(join(tmpdir(), "stube-shell-"));
  const config = shellConfig(options);
  // Vitest sets `NODE_ENV=test`, which builds Svelte's larger development code.
  vi.stubEnv("NODE_ENV", "production");
  try {
    await build({
      ...config,
      configFile: false,
      logLevel: "silent",
      build: { ...config.build, outDir: dir, emptyOutDir: true },
    });
  } finally {
    vi.unstubAllEnvs();
  }
  return {
    dir,
    read: (file) => readFileSync(join(dir, file), "utf8"),
    runtimeFiles: readdirSync(join(dir, "assets", "rt")),
  };
}
