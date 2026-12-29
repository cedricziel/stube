import { en } from "./en.ts";

/** Every text of the desktop in one language. */
export type Texts = typeof en;

/** The desktop's texts; read them when they are shown, never while a file loads. */
export const texts = (): Texts => en;
