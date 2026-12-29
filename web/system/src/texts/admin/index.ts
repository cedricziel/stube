import { en } from "./en.ts";

/** Every text of Admin in one language. */
export type AdminTexts = typeof en;

/**
 * The texts of Admin; read them when they are shown, never while a file loads. Apart from those of
 * Settings, so that Admin stays in English until all of it is translated.
 */
export const adminTexts = (): AdminTexts => en;
