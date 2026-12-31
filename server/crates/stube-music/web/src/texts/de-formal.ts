import { de } from "./de.ts";
import type { Texts } from "./index.ts";

/** German with "Sie": only the texts that differ from `de.ts`. */
export const deFormal: Texts = {
  ...de,
  albumGone: "Dieses Album ist für Sie nicht mehr verfügbar.",
  albumFailed:
    "Das Album konnte nicht abgespielt werden. Versuchen Sie es noch einmal.",
  chooseView: "Wählen Sie oben Alben, Künstler oder Titel, um weiterzumachen.",
  empty: {
    ...de.empty,
    add: "Fügen Sie in Dateien Musikdateien hinzu, dann erscheinen sie hier.",
    tryOther: "Versuchen Sie es mit einem anderen Namen.",
  },
  player: {
    ...de.player,
    trackGone: "Dieser Titel ist für Sie nicht mehr verfügbar.",
    gone: "Der Titel ist für Sie nicht mehr verfügbar.",
  },
};
