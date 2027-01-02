import { upload } from "./upload-de.ts";
import type { PaperworkTexts } from "./paperwork-en.ts";

const pages = (count: number): string =>
  count === 1 ? "1 Seite" : `${String(count)} Seiten`;

/** Sender, date and amount of a file, and adding a letter, in German; `paperwork-de-formal.ts` has what differs. */
export const paperwork: PaperworkTexts = {
  title: "Unterlagen",
  cancel: "Abbrechen",
  fields: {
    sender: "Absender",
    date: "Datum des Briefs",
    amount: "Betrag",
    currency: "Währung",
    suggested: "Vorschlag",
    noAmount: (example) => `Gib einen Betrag ein, zum Beispiel ${example}.`,
    readAs: (amount) => `Das sind ${amount}.`,
  },
  refused: {
    overtaken: (now) =>
      `Jemand anderes hat das inzwischen geändert. ${now === null ? "Jetzt steht dort nichts." : `Jetzt steht dort: ${now}.`} Speichere noch einmal, um es durch deine Angaben zu ersetzen.`,
    forbidden:
      "Du kannst diese Datei nicht mehr ändern. Es wurde nichts gespeichert.",
    gone: "Diese Datei ist nicht mehr verfügbar. Es wurde nichts gespeichert.",
    unsure: "Stube hat das Speichern nicht bestätigt. Versuche es noch einmal.",
    other: (why) => `Der Server meldet: „${why}“`,
  },
  details: {
    save: "Speichern",
    edit: "Ändern",
    add: "Absender, Datum und Betrag hinzufügen",
    remove: "Aus den Unterlagen entfernen",
    saved: "Gespeichert.",
    removed: "Aus den Unterlagen entfernt. Die Datei ist noch da.",
    undo: "Rückgängig",
    undone: "Rückgängig gemacht.",
    kept: "Jemand anderes hat inzwischen Angaben hinzugefügt. Sie bleiben erhalten.",
    gone: "Diese Datei ist nicht mehr verfügbar.",
  },
  letter: {
    title: "Unterlagen hinzufügen",
    about:
      "Fotografiere jede Seite eines Briefs, oder wähle eine PDF-Datei aus einem Scanner. Aus den Fotos wird eine PDF-Datei ohne Angaben zu Ort und Kamera. Die Fotos selbst werden weder geändert noch gelöscht.",
    named: (day) => `Brief ${day}`,
    pages: "Seiten",
    page: (number) => `Seite ${String(number)}`,
    up: (number) => `Seite ${String(number)} nach oben verschieben`,
    down: (number) => `Seite ${String(number)} nach unten verschieben`,
    remove: (number) => `Seite ${String(number)} entfernen`,
    removePdf: "Entfernen",
    choose: "Fotos oder PDF wählen",
    addPages: "Seiten hinzufügen",
    has: (count) => `Der Brief hat ${pages(count)}.`,
    moved: (from, to) => `Seite ${String(from)} ist jetzt Seite ${String(to)}.`,
    pageRemoved: (number, left) =>
      `Seite ${String(number)} wurde entfernt. Der Brief hat ${pages(left)}.`,
    pdfAlone:
      "Eine PDF-Datei ist ein eigener Brief. Füge sie allein hinzu, ohne Bilder oder eine andere PDF-Datei.",
    noPicture: (file) =>
      `„${file}“ ist kein Bild, das dieses Gerät anzeigen kann, und wurde deshalb weggelassen.`,
    tooMany: (most) =>
      `Ein Brief hat höchstens ${String(most)} Seiten. Die Bilder danach wurden weggelassen.`,
    tooLarge:
      "Diese Fotos sind zusammen größer als 100 MiB. Entferne einige Seiten und füge sie als zweiten Brief hinzu.",
    name: "Name",
    noName: "Gib einen Namen ein.",
    badName: "Ein Name darf weder / noch \\ enthalten.",
    optional: "Optional. Die Suche findet den Brief auch damit.",
    findingFolder: "Ordner wird gesucht",
    folder: "Ordner",
    noFolder: "Wähle einen Ordner.",
    folderFailed: (folder) => `„${folder}“ konnte nicht geöffnet werden.`,
    otherFolder: "Anderen Ordner wählen",
    onlyYou: "Nur du kannst sehen, was hier liegt",
    whoUnknown: "Noch nicht bekannt, wer sehen kann, was hier liegt",
    notMade: (folder, why) =>
      `Der Ordner „${folder}“ konnte nicht erstellt werden. ${why === null ? "Die Verbindung ist abgebrochen." : `Der Server meldet: „${why}“`}`,
    notMadeFull: (folder, problem) =>
      `Der Ordner „${folder}“ konnte nicht erstellt werden. ${upload.noSpace(problem)}`,
    folderThere: (folder) =>
      `Den Ordner „${folder}“ gibt es schon. Prüfe, wer ihn sehen kann, und füge den Brief dann noch einmal hinzu.`,
    add: "Brief hinzufügen",
    added: (name, place) => `„${name}“ liegt jetzt in „${place}“.`,
    notNoted: (name, typed) =>
      typed
        ? `„${name}“ wurde gespeichert, aber nicht Absender, Datum und Betrag. Füge sie unter „Details“ hinzu.`
        : `„${name}“ wurde gespeichert, steht aber noch nicht bei den Unterlagen. Füge unter „Details“ Absender, Datum oder Betrag hinzu.`,
    tryAgain: "Noch einmal versuchen",
    gone: (name) => `„${name}“ ist nicht mehr verfügbar.`,
    othersKept: (name) =>
      `Zu „${name}“ gibt es schon andere Angaben. Sie bleiben erhalten.`,
    noted: (name, typed) =>
      typed
        ? `Absender, Datum und Betrag von „${name}“ wurden gespeichert.`
        : `„${name}“ steht jetzt bei den Unterlagen.`,
  },
};
