import { windowTexts } from "./context.ts";
import { type ImportTexts, importing } from "./import-en.ts";

export type { ImportTexts } from "./import-en.ts";

/** What the preview of a folder of another service says. Call it while a component starts. */
export const importTexts = (): ImportTexts =>
  windowTexts()?.importing ?? importing;
