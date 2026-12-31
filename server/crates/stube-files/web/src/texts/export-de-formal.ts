import { exporting as du } from "./export-de.ts";
import type { ExportTexts } from "./export-en.ts";

/** Copying a folder to a place of the person's choice, in German with "Sie": only the texts that differ. */
export const exporting: ExportTexts = {
  ...du,
  about:
    "Wählen Sie einen privaten Ort, der nicht in einem synchronisierten Ordner liegt. „Dateien“ legt dort einen neuen Ordner an und vergleicht jede gespeicherte Kopie mit Stube.",
  what: "Kopiert werden die aktuellen Dateien, die Sie öffnen können, auch versteckte Dateien und Ordner. Nicht dabei sind Serverordner, der Papierkorb und unfertige Uploads.",
  partial: "Wenn Sie anhalten, bleibt eine unvollständige Kopie zurück.",
  failed:
    "Der Export wurde nicht fertig. Prüfen Sie, ob Sie in den Ordner schreiben dürfen und ob genug Platz frei ist. Versuchen Sie es dann noch einmal.",
  check:
    "Sehen Sie sich diese Punkte an, bevor Sie sich auf die Kopie verlassen.",
  issues: {
    ...du.issues,
    changed:
      "Während des Exports hat sich etwas geändert. Sehen Sie nach, was sich geändert hat, und exportieren Sie noch einmal.",
  },
};
