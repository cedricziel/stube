import type { RequestsTexts } from "./requests-en.ts";

/** Links with which other people send files, in German; `requests-de-formal.ts` has what differs. */
export const requests: RequestsTexts = {
  title: "Dateianfragen",
  done: "Fertig",
  link: "Link zum Hochladen",
  once: "Kopiere diesen Link, bevor du das Fenster schließt. Er wird nur einmal angezeigt.",
  copy: "Link kopieren",
  copied: "Link kopiert.",
  notCopied:
    "Der Link konnte nicht kopiert werden. Markiere ihn und kopiere ihn selbst.",
  about: [
    "Wer diesen Link hat, kann Dateien in den Ordner „",
    "“ hochladen, dort aber nichts sehen und nichts herunterladen. Jede Datei darf bis zu 100 MB groß sein.",
  ],
  lasts: "Gültig für",
  days: (count) => (count === 1 ? "1 Tag" : `${String(count)} Tage`),
  create: "Link erstellen",
  notCreated:
    "Die Anfrage konnte nicht erstellt werden. Prüfe, ob du diesen Ordner ändern und teilen kannst.",
  mine: "Meine laufenden Anfragen",
  loading: "Wird geladen …",
  none: "Keine laufenden Anfragen.",
  unread:
    "Frühere Anfragen konnten nicht geladen werden. Öffne „Dateianfragen“ noch einmal, um es wieder zu versuchen.",
  request: (reference) => `Anfrage ${reference}`,
  until: (day) => `Gültig bis ${day}`,
  end: "Beenden",
  endNamed: (reference, folder) =>
    `Anfrage ${reference} für „${folder}“ beenden`,
  ended:
    "Die Anfrage wurde beendet. Empfangene Dateien sind weiter in dem Ordner.",
  notEnded:
    "Die Anfrage konnte nicht beendet werden. Öffne „Dateianfragen“ noch einmal, um zu sehen, ob sie noch läuft.",
};
