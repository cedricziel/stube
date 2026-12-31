import { files as de, inside } from "./files-de.ts";
import type { FilesTexts } from "./files-en.ts";

/** The lists, places and search of Files in German with "Sie". */
export const files: FilesTexts = {
  ...de,
  folder: {
    ...de.folder,
    hint: "Dateien, die Sie hier hinzufügen, erscheinen in dieser Liste.",
  },
  shared: {
    ...de.shared,
    withYou: "Mit Ihnen geteilt",
    none: "Niemand hat etwas mit Ihnen geteilt",
    noneAbout:
      "Hier erscheinen Dateien und Ordner, die andere mit Ihnen teilen.",
  },
  trash: {
    ...de.trash,
    noneAbout:
      "Gelöschte Dateien bleiben hier, bis die Frist Ihres Haushalts abläuft.",
  },
  search: {
    ...de.search,
    title: "Ihre Dateien durchsuchen",
    about: (folder) =>
      `Geben Sie einen Teil des Namens oder Text aus einer Datei ein${folder === null ? "" : `, um in ${inside(folder)} zu suchen`}.`,
    short: "Geben Sie noch etwas mehr ein",
    noneWord:
      "Versuchen Sie es mit einem ganzen Wort oder mindestens drei Buchstaben.",
    noneIn: (folder) =>
      `Es wurde nur in ${inside(folder)} gesucht. Schalten Sie die Einschränkung aus, um alle Dateien zu durchsuchen.`,
    noneAbout:
      "Prüfen Sie die Schreibweise oder versuchen Sie es mit weniger Wörtern.",
  },
};
