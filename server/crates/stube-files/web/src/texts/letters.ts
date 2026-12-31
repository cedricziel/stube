import { windowTexts } from "./context.ts";
import { letters, type LettersTexts } from "./letters-en.ts";

/** What the list of paperwork says. Call it while a component starts. */
export const lettersTexts = (): LettersTexts =>
  windowTexts()?.letters ?? letters;
