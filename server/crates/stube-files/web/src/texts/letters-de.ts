import type { LettersTexts } from "./letters-en.ts";

/** The list of all letters and bills in German; `letters-de-formal.ts` has what differs. */
export const letters: LettersTexts = {
  tryAgain: "Noch einmal versuchen",
  year: "Jahr",
  allYears: "Alle Jahre",
  bare: "Ohne Angaben",
  search: "Unterlagen durchsuchen",
  example: "Absender, Betrag oder Wörter",
  download: "Liste herunterladen",
  inBrowser: "Öffne „Dateien“ im Browser, um diese Liste herunterzuladen.",
  cut: (most, download, year) =>
    `${download ? "Die Liste und die heruntergeladene Datei enthalten" : "Die Liste enthält"} nur die ${String(most)} besten Treffer.${year ? "" : " Wähle ein Jahr, um weniger zu sehen."}`,
  done: {
    title: "Alles erledigt",
    about: "Jeder Brief hat einen Absender, ein Datum oder einen Betrag.",
  },
  nothing: {
    title: "Nichts gefunden",
    about: "Versuche es mit einem anderen Jahr oder anderen Wörtern.",
  },
  none: {
    title: "Noch keine Unterlagen",
    about:
      "Hier stehen Briefe, die du mit „Unterlagen hinzufügen“ hochlädst. Damit eine andere Datei hier steht, füge unter „Details“ ihren Absender, ihr Datum oder ihren Betrag hinzu.",
  },
  name: "Name",
  actions: "Aktionen",
  folder: "Ordner",
  inFolder: (name) => `„${name}“ im Ordner anzeigen`,
  describe: "Ergänzen",
  describeNamed: (name) => `Angaben zu „${name}“ ergänzen`,
  restFailed: "Der Rest konnte nicht geladen werden.",
  notSaved:
    "Die Liste konnte nicht bis zum Ende gelesen werden. Deshalb wurde keine Datei gespeichert. Versuche es noch einmal.",
  couldNotSave:
    "Die Liste konnte nicht gespeichert werden. Versuche es noch einmal.",
  tooLarge: (year) =>
    year
      ? "Die Liste ist zu groß, um sie hier zu speichern. Öffne „Dateien“ im Browser, um sie herunterzuladen."
      : "Die Liste ist zu groß, um sie hier zu speichern. Wähle ein Jahr, um sie kleiner zu machen, oder öffne „Dateien“ im Browser, um sie herunterzuladen.",
  file: (year) => (year ? `Unterlagen ${year}` : "Unterlagen"),
  head: ["Name", "Ordner", "Absender", "Datum", "Betrag", "Währung", "Link"],
  form: {
    title: "Angaben ergänzen",
    last: "Das war der letzte Brief ohne Angaben in dieser Liste.",
    refused:
      "Du kannst zu diesem Brief keine Angaben hinzufügen. Vielleicht wurde er inzwischen geändert.",
    unread: "Dieser Brief konnte nicht geladen werden.",
    savedLast: "Gespeichert. Das war der letzte Brief.",
    savedNext: (name) => `Gespeichert. Nächster Brief: „${name}“`,
    nextFailed:
      "Die Angaben wurden gespeichert, aber der nächste Brief konnte nicht geladen werden.",
    show: "Brief anzeigen",
    hide: "Brief ausblenden",
    opening: "Brief wird geladen",
    notShown: "Der Brief konnte nicht angezeigt werden.",
    picture: "Bild",
    close: "Schließen",
    next: "Speichern und weiter",
    sure: "Ohne Speichern schließen?",
    sureAbout: (name) =>
      `Was du zu „${name}“ eingegeben hast, ist nicht gespeichert.`,
    keep: "Weiter bearbeiten",
    leave: "Ohne Speichern schließen",
  },
};
