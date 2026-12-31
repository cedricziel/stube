import type { Catalogue } from "./catalogue.ts";
import { loadUiTexts, type UiTexts } from "./index.ts";
import { loadProblemWords } from "./problems.ts";

/** A window does not stay empty longer than this for its translation. */
const PATIENCE_MS = 10_000;

/**
 * Loads the language of a translated window: the `load` of its own catalogues, the server's
 * problems and the texts for `provideUiTexts`. Null in English, which is there at once. A
 * language that fails or has not arrived in time leaves the window English.
 */
export function translateWindow(
  el: HTMLElement,
  locale: string,
  ...own: Catalogue<unknown>["load"][]
): Promise<UiTexts> | null {
  const loads = [loadProblemWords, ...own];
  const german = loads.map((load) => load(locale));
  if (german.every((loading) => loading === null)) return null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<null>((resolve) => {
    timer = setTimeout(resolve, PATIENCE_MS, null);
  });
  const english = (): Promise<UiTexts> => {
    // Also what arrived already goes, so that the window does not mix the two.
    for (const load of loads) void load("en");
    return loadUiTexts("en");
  };
  return Promise.race([Promise.all([loadUiTexts(locale), ...german]), late])
    .then((arrived) => {
      if (!arrived) return english();
      // The desktop marks every app as English.
      el.lang = "de";
      return arrived[0];
    }, english)
    .finally(() => {
      clearTimeout(timer);
    });
}
