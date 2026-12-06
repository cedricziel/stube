import { loadSources, TOKENS_DIR, type Sources } from "../src/model.ts";

/** The committed build sources, with `contrastMore` replaced when given. */
export function sources(contrastMore?: Sources["contrastMore"]): Sources {
  const committed = loadSources(TOKENS_DIR);
  return contrastMore === undefined
    ? committed
    : { ...committed, contrastMore };
}
