export type { PaperworkTexts } from "./paperwork-en.ts";
import { windowTexts } from "./context.ts";
import { paperwork, type PaperworkTexts } from "./paperwork-en.ts";

/** What the fields of a letter and the dialog that adds one say. Call it while a component starts. */
export const paperworkTexts = (): PaperworkTexts =>
  windowTexts()?.paperwork ?? paperwork;
