import { fileURLToPath } from "node:url";
import { loadSources, type Sources } from "../src/model.ts";

export const TOKENS_DIR = fileURLToPath(
  new URL("../../../../design/tokens/", import.meta.url),
);

/** The committed build sources, optionally with more-contrast overrides. */
export function sources(contrastMore: Sources["contrastMore"] = {}): Sources {
  return { ...loadSources(TOKENS_DIR), contrastMore };
}
