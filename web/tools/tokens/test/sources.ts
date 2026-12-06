import { loadSources, TOKENS_DIR, type Sources } from "../src/model.ts";

/** The committed build sources, optionally with more-contrast overrides. */
export function sources(contrastMore: Sources["contrastMore"] = {}): Sources {
  return { ...loadSources(TOKENS_DIR), contrastMore };
}
