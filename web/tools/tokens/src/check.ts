/** `make tokens-check`: every token check of design D19; exits non-zero naming each failure. */
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { checkContrast } from "./contrast.ts";
import { FONTS_DIR, fontErrors, loadFontLock } from "./fonts.ts";
import { buildIcons, loadIconMap, noticeErrors } from "./icons.ts";
import { handwrittenErrors, roleErrors, syncErrors } from "./sync.ts";
import { outputs } from "./generate.ts";
import {
  HANDOFF_FILE,
  loadSources,
  readJson,
  ROOT,
  TOKENS_DIR,
} from "./model.ts";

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
  const handoff = readJson(HANDOFF_FILE);
  const sourceErrors = [
    ...syncErrors(handoff, sources),
    ...handwrittenErrors(sources),
    ...roleErrors(sources),
  ];
  const iconSet = buildIcons(loadIconMap());
  // Contrast and generation need resolvable sources, a valid font lock and valid icons; those
  // checks need nothing else, so they always run.
  const blocking = [
    ...sourceErrors,
    ...fontErrors(FONTS_DIR),
    ...iconSet.errors,
    ...noticeErrors(),
  ];
  const failures =
    blocking.length > 0
      ? blocking
      : [
          ...staleOutputs(
            outputs(sources, loadFontLock(), iconSet.icons),
            read,
          ).map((path) => `${path} is stale: run make tokens`),
          ...checkContrast(sources),
        ];
  for (const failure of failures) console.error(`tokens-check: ${failure}`);
  process.exitCode = failures.length > 0 ? 1 : 0;
}
