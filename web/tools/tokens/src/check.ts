/** `make tokens-check`: every token check of design D19; exits non-zero naming each failure. */
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { checkContrast } from "./contrast.ts";
import { outputs } from "./generate.ts";
import { loadSources, ROOT, TOKENS_DIR } from "./model.ts";

/** The generated files whose committed content differs from a fresh generation. */
export function staleOutputs(
  expected: Map<string, string>,
  read: (path: string) => string | undefined,
): string[] {
  return [...expected]
    .filter(([path, content]) => read(path) !== content)
    .map(([p]) => p);
}

if (import.meta.main) {
  const sources = loadSources(TOKENS_DIR);
  const read = (path: string): string | undefined => {
    const file = join(ROOT, path);
    return existsSync(file) ? readFileSync(file, "utf8") : undefined;
  };
  const failures = [
    ...staleOutputs(outputs(sources), read).map(
      (path) => `${path} is stale: run make tokens`,
    ),
    ...checkContrast(sources),
  ];
  for (const failure of failures) console.error(`tokens-check: ${failure}`);
  process.exitCode = failures.length > 0 ? 1 : 0;
}
