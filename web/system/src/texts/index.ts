import { en } from "./en.ts";

/** Every text of Settings and Admin in one language. */
export type Texts = typeof en;

/** The texts of Settings and Admin; read them when they are shown, never while a file loads. */
export const texts = (): Texts => en;
