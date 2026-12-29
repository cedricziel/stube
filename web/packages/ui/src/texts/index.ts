import { getContext, setContext } from "svelte";
import { en } from "./en.ts";

/** The texts built into the shared components, in one language. */
export type UiTexts = typeof en;

const KEY = Symbol("ui-texts");

/** The texts of the window a component is in; English unless the window provides others. */
export const uiTexts = (): UiTexts =>
  getContext<UiTexts | undefined>(KEY) ?? en;

/**
 * Gives every shared component inside the calling one these texts. A window calls it once its
 * own texts are translated, so that no window mixes two languages.
 */
export const provideUiTexts = (texts: UiTexts): void => {
  setContext(KEY, texts);
};

/** The texts for a `session.locale`; German loads on demand. */
export const loadUiTexts = async (locale: string): Promise<UiTexts> =>
  /^de(-|$)/i.test(locale) ? (await import("./de.ts")).de : en;
