/** The line about mounted folders in German, which addresses nobody; worded as in Music. */
import type { MountedTexts } from "./mounted-en.ts";

export const mountedDe: MountedTexts = {
  locale: "de",
  read: (read, all) => `Bisher sind ${read} von ${all} Fotos und Videos aus eingebundenen Ordnern eingelesen.`,
  full: "Der Server ist fast voll. Es geht weiter, wenn wieder mehr Platz ist.",
};
