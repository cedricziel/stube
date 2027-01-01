import type { FilesTexts } from "./files-en.ts";

const HERE = "diesem Ordner";
/** A folder by its name in quotes, after "in". */
export const inside = (folder: string): string =>
  folder === HERE ? HERE : `„${folder}“`;

/** The lists, places and search of Files in German with "du"; `files-de-formal.ts` has what differs. */
export const files: FilesTexts = {
  places: {
    title: "Orte",
    home: "Eigene Dateien",
    filesOf: (owner) => (owner ? `Dateien von ${owner}` : "Geteilte Dateien"),
    shared: "Mit mir geteilt",
    paperwork: "Unterlagen",
    trash: "Papierkorb",
    mounts: "Serverordner",
  },
  kinds: {
    folder: "Ordner",
    image: "Bild",
    audio: "Audio",
    video: "Video",
    pdf: "PDF",
    text: "Text",
    file: "Datei",
  },
  columns: {
    name: "Name",
    modified: "Geändert",
    size: "Größe",
    shared: "Geteilt",
  },
  sortBy: {
    name: "Nach Namen sortieren",
    modified: "Nach Änderungsdatum sortieren",
    size: "Nach Größe sortieren",
  },
  sorts: {
    name: { label: "Nach Namen sortieren", up: "A bis Z", down: "Z bis A" },
    modified: {
      label: "Nach Änderungsdatum sortieren",
      up: "älteste zuerst",
      down: "neueste zuerst",
    },
    size: {
      label: "Nach Größe sortieren",
      up: "kleinste zuerst",
      down: "größte zuerst",
    },
  },
  scan: {
    waiting: "Wird noch gelesen",
    read: "Gelesen. Die Suche findet den Text darin",
    partial: "Teilweise gelesen. Die Suche findet den Text einiger Seiten",
    "no-words": "Kein Text gefunden",
    failed: "Konnte nicht gelesen werden. Die Suche findet nur den Namen",
    off: "Nicht gelesen. Das Lesen von Scans ist ausgeschaltet",
  },
  folder: {
    empty: "Dieser Ordner ist leer",
    hint: "Dateien, die du hier hinzufügst, erscheinen in dieser Liste.",
    holdsNothing: "Leer",
    holds: (count, one) => `${count} ${one ? "Objekt" : "Objekte"}`,
  },
  shared: {
    untitled: "Ohne Namen",
    by: (who) => `Geteilt von ${who}`,
    withYou: "Mit dir geteilt",
    edit: "Ansehen und ändern",
    view: "Nur ansehen",
    none: "Niemand hat etwas mit dir geteilt",
    noneAbout: "Hier erscheinen Dateien und Ordner, die andere mit dir teilen.",
  },
  trash: {
    trashed: (date) => `Gelöscht: ${date}`,
    none: "Der Papierkorb ist leer",
    noneAbout:
      "Gelöschte Dateien bleiben hier, bis die Frist deines Haushalts abläuft.",
  },
  actions: {
    open: "Öffnen",
    deleteKey: "Entf",
    openWith: (app) => `Mit ${app} öffnen`,
    details: "Details",
    move: "Verschieben …",
    rename: "Umbenennen",
    trash: "In den Papierkorb",
    cancel: "Abbrechen",
  },
  search: {
    label: "Dateien suchen",
    placeholder: "Teil eines Namens oder Text in einer Datei",
    close: "Suche schließen",
    here: HERE,
    onlyIn: (folder) => `Nur in ${inside(folder)}`,
    title: "Deine Dateien durchsuchen",
    about: (folder) =>
      `Gib einen Teil des Namens oder Text aus einer Datei ein${folder === null ? "" : `, um in ${inside(folder)} zu suchen`}.`,
    short: "Gib noch etwas mehr ein",
    shortAbout: (least) =>
      `Es müssen mindestens ${String(least)} Zeichen sein.`,
    searching: "Suche läuft",
    results: "Suchergebnisse",
    count: (count, more) =>
      count === 0
        ? "Keine Ergebnisse"
        : `${more ? "Mindestens " : ""}${String(count)} ${count === 1 ? "Ergebnis" : "Ergebnisse"}`,
    none: (text) => `Keine Dateien zu „${text}“ gefunden`,
    noneWord:
      "Versuche es mit einem ganzen Wort oder mindestens drei Buchstaben.",
    noneIn: (folder) =>
      `Es wurde nur in ${inside(folder)} gesucht. Schalte die Einschränkung aus, um alle Dateien zu durchsuchen.`,
    noneAbout: "Prüfe die Schreibweise oder versuche es mit weniger Wörtern.",
    showIn: (name) => `${name} im Ordner anzeigen`,
    more: "Mehr anzeigen",
    moreUnread: "Weitere Ergebnisse konnten nicht geladen werden.",
    tryAgain: "Noch einmal versuchen",
  },
};
