import { paper as du } from "./paper-de.ts";
import type { PaperTexts } from "./paper-en.ts";

const formal = (text: string): string =>
  text
    .replace("Lade sie", "Laden Sie sie")
    .replace("Lade die", "Laden Sie die");

/** The pages of a PDF and the words of an office document, in German with "Sie". */
export const paper: PaperTexts = {
  ...du,
  trouble: {
    protected: formal(du.trouble.protected),
    broken: formal(du.trouble.broken),
    slow: formal(du.trouble.slow),
    long: formal(du.trouble.long),
  },
  without: {
    layout: formal(du.without.layout),
    formulas: formal(du.without.formulas),
  },
  goesOn: formal(du.goesOn),
};
