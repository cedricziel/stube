import { en } from "./en.ts";

/** Every text of the desktop in one language. */
export type Texts = typeof en;

let current: Texts = en;

/** The desktop's texts; read them when they are shown, never while a file loads. */
export const texts = (): Texts => current;

/**
 * Loads the texts for a `session.locale` before the desktop shows, and says which language they
 * are in. The page loads again when the language changes, so shown texts never do.
 */
export async function loadTexts(locale: string): Promise<"de" | "en"> {
  if (!/^de(-|$)/i.test(locale)) {
    current = en;
    return "en";
  }
  current = /^de-x-formal$/i.test(locale)
    ? (await import("./de-formal.ts")).deFormal
    : (await import("./de.ts")).de;
  return "de";
}
