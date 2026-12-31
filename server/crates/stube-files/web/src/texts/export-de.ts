import type { ExportTexts } from "./export-en.ts";

/** Copying a folder to a place of the person's choice, in German; `export-de-formal.ts` has what differs. */
export const exporting: ExportTexts = {
  title: (folder) => `„${folder}“ exportieren`,
  about:
    "Wähle einen privaten Ort, der nicht in einem synchronisierten Ordner liegt. „Dateien“ legt dort einen neuen Ordner an und vergleicht jede gespeicherte Kopie mit Stube.",
  what: "Kopiert werden die aktuellen Dateien, die du öffnen kannst, auch versteckte Dateien und Ordner. Nicht dabei sind Serverordner, der Papierkorb und unfertige Uploads.",
  choose: "Ziel wählen",
  copying: "Dateien werden kopiert und geprüft",
  now: "Wird kopiert und geprüft …",
  partial: "Wenn du anhältst, bleibt eine unvollständige Kopie zurück.",
  stop: "Anhalten",
  close: "Schließen",
  failed:
    "Der Export wurde nicht fertig. Prüfe, ob du in den Ordner schreiben darfst und ob genug Platz frei ist. Versuche es dann noch einmal.",
  verified: (count) =>
    count === 1 ? "1 Datei geprüft" : `${String(count)} Dateien geprüft`,
  destination: (folder) => `Ziel: ${folder}`,
  check: "Sieh dir diese Punkte an, bevor du dich auf die Kopie verlässt.",
  issues: {
    unlisted: (path) =>
      `${path || "Gewählter Ordner"}: Ordner konnte nicht gelesen werden`,
    external: (path) => `${path}: liegt in einem Serverordner`,
    renamed: (path, name) =>
      `${path}: Name schon vergeben, gespeichert als ${name}`,
    noChecksum: (path) => `${path}: ohne Prüfsumme, nicht kopiert`,
    mismatch: (path) => `${path}: Kopie stimmt nicht überein`,
    unverified: (path) => `${path}: konnte nicht geprüft werden`,
    notCopied: (path) => `${path}: konnte nicht kopiert werden`,
    changesUnknown:
      "Es konnte nicht geprüft werden, ob sich während des Exports etwas geändert hat.",
    changed:
      "Während des Exports hat sich etwas geändert. Sieh nach, was sich geändert hat, und exportiere noch einmal.",
  },
};
