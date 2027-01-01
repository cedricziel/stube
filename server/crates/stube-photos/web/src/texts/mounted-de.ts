/** The line about mounted folders in German, which addresses nobody; the folders are named as in Admin. */
import type { MountedTexts } from "./mounted-en.ts";

export const mountedDe: MountedTexts = {
  locale: "de",
  read: (read, all) =>
    `Bisher sind ${read} von ${all} Fotos und Videos aus Ordnern auf den Festplatten des Servers eingelesen.`,
  full: "Der Server ist fast voll. Es geht weiter, wenn wieder mehr Platz ist.",
};
