import { upload } from "./upload-de-formal.ts";
import { paperwork as du } from "./paperwork-de.ts";
import type { PaperworkTexts } from "./paperwork-en.ts";

/** Sender, date and amount of a file, and adding a letter, in German with "Sie": only the texts that differ. */
export const paperwork: PaperworkTexts = {
  ...du,
  fields: {
    ...du.fields,
    noAmount: (example) =>
      `Geben Sie einen Betrag ein, zum Beispiel ${example}.`,
  },
  refused: {
    ...du.refused,
    overtaken: (now) =>
      du.refused
        .overtaken(now)
        .replace("Speichere noch", "Speichern Sie noch")
        .replace("deine Angaben", "Ihre Angaben"),
    forbidden:
      "Sie können diese Datei nicht mehr ändern. Es wurde nichts gespeichert.",
    unsure:
      "Stube hat das Speichern nicht bestätigt. Versuchen Sie es noch einmal.",
  },
  letter: {
    ...du.letter,
    about:
      "Fotografieren Sie jede Seite eines Briefs, oder wählen Sie eine PDF-Datei aus einem Scanner. Aus den Fotos wird eine PDF-Datei ohne Angaben zu Ort und Kamera. Die Fotos selbst werden weder geändert noch gelöscht.",
    pdfAlone:
      "Eine PDF-Datei ist ein eigener Brief. Fügen Sie sie allein hinzu, ohne Bilder oder eine andere PDF-Datei.",
    tooLarge:
      "Diese Fotos sind zusammen größer als 100 MiB. Entfernen Sie einige Seiten und fügen Sie sie als zweiten Brief hinzu.",
    noName: "Geben Sie einen Namen ein.",
    noFolder: "Wählen Sie einen Ordner.",
    onlyYou: "Nur Sie können sehen, was hier liegt",
    notMadeFull: (folder, problem) =>
      `Der Ordner „${folder}“ konnte nicht erstellt werden. ${upload.noSpace(problem)}`,
    folderThere: (folder) =>
      `Den Ordner „${folder}“ gibt es schon. Prüfen Sie, wer ihn sehen kann, und fügen Sie den Brief dann noch einmal hinzu.`,
    notNoted: (name, typed) =>
      typed
        ? `„${name}“ wurde gespeichert, aber nicht Absender, Datum und Betrag. Fügen Sie sie unter „Details“ hinzu.`
        : `„${name}“ wurde gespeichert, steht aber noch nicht bei den Unterlagen. Fügen Sie unter „Details“ Absender, Datum oder Betrag hinzu.`,
  },
};
