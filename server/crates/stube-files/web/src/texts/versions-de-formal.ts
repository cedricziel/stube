import { versions as du } from "./versions-de.ts";
import type { VersionsTexts } from "./versions-en.ts";

/** The earlier saves of a file in German with "Sie": only the texts that differ. */
export const versions: VersionsTexts = {
  ...du,
  nothing: "Es gibt keine Versionen dieser Notiz, die Sie sehen können.",
  problems: {
    ...du.problems,
    changed:
      "Die Datei wurde geändert. Aktualisieren Sie die Versionen, bevor Sie eine wiederherstellen.",
    unsure:
      "Das Wiederherstellen wurde nicht bestätigt. Versuchen Sie es noch einmal.",
  },
  text: {
    ...du.text,
    notShown:
      "Diese Version lässt sich hier nicht anzeigen. Wiederherstellen können Sie sie trotzdem.",
  },
};
