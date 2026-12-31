import { ProblemError } from "@stube/sdk";
import { clientProblem } from "../api.ts";
import { window as du } from "./notes-de.ts";
import type { NotesTexts } from "./notes-en.ts";

/** The window of Notes in German with "Sie": only the texts that differ. */
export const window: NotesTexts = {
  ...du,
  problem: (error) =>
    error instanceof ProblemError
      ? du.problem(error)
      : clientProblem(
          "Die Notizen konnten nicht geladen werden",
          "Prüfen Sie die Verbindung und versuchen Sie es noch einmal.",
        ),
  who: {
    ...du.who,
    alone: "Nur Sie können dieses Notizbuch sehen",
    shared: "Mit Ihnen geteilt",
  },
  closed: "Sie können dieses Notizbuch nicht öffnen",
  none: "Hier sind noch keine Notizen. Markdown-Dateien, die Sie in der App „Dateien“ in diesen Ordner legen, erscheinen auch hier.",
  first: "Schreiben Sie Ihre erste Notiz",
  choose: "Wählen Sie eine Notiz",
  hidden:
    "Namen, die mit einem Punkt beginnen, bleiben ausgeblendet. Ändern Sie den Link, um diese Notiz anzulegen.",
  unsaved:
    "Eine Notiz konnte nicht gespeichert werden. Schließen Sie das Fenster noch einmal, um es ohne sie zu verlassen.",
  noSearch:
    "Die Suche konnte nicht geladen werden. Versuchen Sie es noch einmal.",
  deleted: {
    ...du.deleted,
    elsewhere: (title) =>
      `„${title}“ ist wieder da, aber den Ordner gibt es nicht mehr. Suchen Sie die Notiz in Dateien.`,
  },
  move: {
    ...du.move,
    noFolder:
      "Dieses Notizbuch hat keinen anderen Ordner. In Dateien können Sie einen anlegen.",
    unchecked:
      "Links werden nicht geändert, weil Sie nicht das ganze Notizbuch öffnen können.",
  },
  find: {
    ...du.find,
    best: "Nur die besten Treffer werden angezeigt. Mit einem weiteren Wort finden Sie andere.",
    maybe:
      "Vielleicht gibt es mehr Notizen mit diesen Wörtern. Mit einem weiteren Wort finden Sie sie.",
  },
  books: {
    ...du.books,
    openOne: "Öffnen Sie den Ordner, den Sie verwenden möchten.",
    readOnly: (name) =>
      `Sie können ${name === undefined ? "diesen Ordner" : `„${name}“`} nicht ändern.`,
    removeAbout: (shared) =>
      `Der Ordner und alle seine Notizen bleiben in Dateien.${shared ? " Das Notizbuch wird für alle entfernt, die es sehen können." : ""} Sie können den Ordner jederzeit wieder als Notizbuch verwenden.`,
  },
};
