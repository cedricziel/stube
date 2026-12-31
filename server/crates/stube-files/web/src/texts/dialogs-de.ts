import type { DialogTexts } from "./dialogs-en.ts";

/** The dialogs for a name and for a folder in German; `dialogs-de-formal.ts` has what differs. */
export const dialogs: DialogTexts = {
  name: "Name",
  badName: "Ein Name darf weder / noch \\ enthalten.",
  taken: "Hier gibt es schon etwas mit diesem Namen.",
  enterName: "Gib einen Namen ein.",
  cancel: "Abbrechen",
  refused: (why) => `Der Server meldet: „${why}“`,
  noAnswer: "Prüfe die Verbindung und versuche es noch einmal.",
  destination: "Ziel",
  up: "Eine Ebene höher",
  spaces: "Bereiche",
  home: "Eigene Dateien",
  openingSpace: "Bereich wird geöffnet …",
  loading: "Wird geladen …",
  noFolders: "Hier sind keine Ordner.",
  unread: () => "Die Ordner konnten nicht geladen werden.",
};
