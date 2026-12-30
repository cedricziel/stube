import { en } from "./en.ts";

/** Every text of Calendar in one language. */
export type Texts = typeof en;

/**
 * The texts; read them when they are shown, never while a file loads. They stay in English until
 * every screen takes its texts from here, so that no window mixes two languages.
 */
export const texts = (): Texts => en;
