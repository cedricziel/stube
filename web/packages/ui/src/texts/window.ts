import type { Catalogue } from "./catalogue.ts";
import { loadUiTexts, type UiTexts } from "./index.ts";
import { loadProblemWords } from "./problems.ts";

/**
 * Loads the language of a translated window: the `load` of its own catalogues, the server's
 * problems and the texts for `provideUiTexts`. Null in English, which is there at once.
 */
export function translateWindow(
  el: HTMLElement,
  locale: string,
  ...own: Catalogue<unknown>["load"][]
): Promise<UiTexts> | null {
  const german = [loadProblemWords, ...own].map((load) => load(locale));
  if (german.every((loading) => loading === null)) return null;
  return Promise.all([loadUiTexts(locale), ...german]).then(([uiTexts]) => {
    // The desktop marks every app as English.
    el.lang = "de";
    return uiTexts;
  });
}
