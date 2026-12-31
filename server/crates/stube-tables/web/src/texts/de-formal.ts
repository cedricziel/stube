import { de } from "./de.ts";
import type { Texts } from "./index.ts";

/** "du" and its verbs in the sentences that several texts share. */
const formal = (words: string) =>
  words
    .replace(
      "Prüfe die Verbindung und versuche es noch einmal.",
      "Prüfen Sie die Verbindung und versuchen Sie es noch einmal.",
    )
    .replace("Versuche es noch einmal", "Versuchen Sie es noch einmal")
    .replace(
      "Lade den neuen Stand und sieh ihn dir an.",
      "Laden Sie den neuen Stand und sehen Sie ihn sich an.",
    )
    .replace(/Deine (Änderung(?:en)?)/, "Ihre $1")
    .replace(/Sieh erst (.*) nach, bevor/, "Sehen Sie erst $1 nach, bevor")
    .replace(
      "bevor du es noch einmal versuchst",
      "bevor Sie es noch einmal versuchen",
    )
    .replace(
      "bevor du noch einmal speicherst",
      "bevor Sie noch einmal speichern",
    )
    .replace(
      "bevor du sie noch einmal anlegst",
      "bevor Sie sie noch einmal anlegen",
    )
    .replace("Lade die Tabelle neu", "Laden Sie die Tabelle neu");

/** German with "Sie": only the texts that differ from `de.ts`. */
export const deFormal: Texts = {
  ...de,
  enterTableName: "Geben Sie der Tabelle einen Namen.",
  noAnswer: formal(de.noAnswer),
  notConfirmed: formal(de.notConfirmed),
  list: {
    ...de.list,
    yours: "Ihre Tabellen",
    start:
      "Legen Sie eine private Tabelle an, zum Beispiel für alles, was es im Haushalt gibt.",
  },
  create: {
    ...de.create,
    about: "Eine Tabelle sehen nur Sie, bis Sie sie teilen.",
    tooOld: formal(de.create.tooOld),
    notConfirmed: formal(de.create.notConfirmed),
  },
  table: { ...de.table, start: "Fügen Sie die erste Zeile hinzu." },
  filter: {
    ...de.filter,
    enterBoolean: "Geben Sie „ja“ oder „nein“ ein.",
  },
  row: {
    ...de.row,
    cannotAdd: "Sie können in dieser Tabelle keine Zeilen mehr hinzufügen.",
    cannotChange: "Sie können diese Zeile ansehen, aber nicht ändern.",
    fillIn: "Tragen Sie ein, was in der neuen Zeile stehen soll.",
    edit: "Ändern Sie die Werte und speichern Sie sie dann.",
    tooOld: formal(de.row.tooOld),
    conflict: formal(de.row.conflict),
    removeNoAnswer: formal(de.row.removeNoAnswer),
    removeNotConfirmed: formal(de.row.removeNotConfirmed),
    removeConflict:
      "Jemand hat diese Zeile inzwischen geändert. Laden Sie erst den neuen Stand, bevor Sie sie löschen.",
  },
  schema: {
    ...de.schema,
    enterColumnName: "Geben Sie der Spalte einen Namen.",
    tooOld: formal(de.schema.tooOld),
    conflict: formal(de.schema.conflict),
  },
  share: {
    ...de.share,
    about:
      "Andere sehen diese Tabelle, sobald Sie sie mit ihnen teilen. „Ändern“ heißt, auch ihre Zeilen zu ändern.",
    onlyYou: "Diese Tabelle sehen nur Sie.",
    noOneElse: "Außer Ihnen ist niemand im Haushalt.",
    tooOld:
      "Dieser Versuch ist zu lange her, um ihn zu wiederholen. Prüfen Sie, wer Zugriff hat, und versuchen Sie es noch einmal.",
    noAnswer: formal(de.share.noAnswer),
    conflict: formal(de.share.conflict),
    notConfirmed: formal(de.share.notConfirmed),
  },
  app: {
    ...de.app,
    enterName: "Geben Sie der App einen Namen.",
    tooOld: formal(de.app.tooOld),
    notConfirmed: formal(de.app.notConfirmed),
    removeTooOld: formal(de.app.removeTooOld),
    removeNotConfirmed: formal(de.app.removeNotConfirmed),
  },
};
