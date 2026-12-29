import { en } from "./en.ts";

/** Every text of Settings in one language. */
export type Texts = typeof en;

let current: Texts = en;

/** The texts of Settings; read them when they are shown, never while a file loads. */
export const texts = (): Texts => current;

/**
 * Makes `texts` speak a `session.locale`. English is there at once (null); German loads first.
 * The page loads again when the language changes, so shown texts never do.
 */
export function loadTexts(locale: string): Promise<void> | null {
  if (!/^de(-|$)/i.test(locale)) {
    current = en;
    return null;
  }
  return (
    /^de-x-formal$/i.test(locale)
      ? import("./de-formal.ts").then((m) => m.deFormal)
      : import("./de.ts").then((m) => m.de)
  ).then((german) => {
    current = german;
  });
}
