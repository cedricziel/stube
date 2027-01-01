import { frame as de } from "./frame-de.ts";
import type { FrameTexts } from "./frame-en.ts";

/** The window of Files around its lists in German with "Sie". */
export const frame: FrameTexts = {
  ...de,
  pages: {
    ...de.pages,
    unopened: (page) =>
      `${page} konnte nicht geöffnet werden. Prüfen Sie die Verbindung und versuchen Sie es noch einmal.`,
  },
  unread: {
    ...de.unread,
    detail: "Prüfen Sie die Verbindung und versuchen Sie es noch einmal.",
  },
  refused: {
    ...de.refused,
    noFolder: "Öffnen Sie einen Ordner, um etwas hochzuladen.",
    viewOnly: (folder) => `Sie können „${folder}“ nur ansehen.`,
    searching: "Schließen Sie die Suche, um einem Ordner Dateien hinzuzufügen.",
    noAdding: (folder) => `Sie dürfen zu „${folder}“ keine Dateien hinzufügen.`,
    noAddingNow: (folder) =>
      `Sie dürfen zu „${folder}“ keine Dateien mehr hinzufügen.`,
    noAccess: (folder) => `Sie haben keinen Zugriff mehr auf „${folder}“.`,
    unchecked: (folder) =>
      `„${folder}“ konnte nicht geprüft werden. Versuchen Sie es noch einmal.`,
  },
  move: {
    ...de.move,
    choose: "Wählen Sie einen Ordner als Ziel.",
    notItem: (name) => `Sie dürfen „${name}“ nicht verschieben.`,
    notInto: (folder) => `Sie dürfen zu „${folder}“ nichts hinzufügen.`,
  },
  link: {
    ...de.link,
    notCopied:
      "Der Link konnte nicht kopiert werden. Markieren Sie ihn und kopieren Sie ihn selbst.",
  },
  download: {
    ...de.download,
    signedOut:
      "Sie sind abgemeldet. Melden Sie sich wieder an, um den Ordner herunterzuladen.",
    gone: "Der Ordner wurde entfernt, oder Sie haben keinen Zugriff mehr darauf.",
    busy: "Das waren zu viele Anfragen auf einmal. Versuchen Sie es gleich noch einmal.",
    started: "Ihr Browser kümmert sich um den Download.",
    startedFolder:
      "Ihr Browser kümmert sich um den Download. Der Ordner kommt als ZIP.",
  },
  cut: (name, count) =>
    de
      .cut(name, count)
      .replace(
        "Öffne einen Ordner und füge",
        "Öffnen Sie einen Ordner und fügen Sie",
      ),
  copy: (name, count) =>
    de
      .copy(name, count)
      .replace(
        "Öffne einen Ordner und füge",
        "Öffnen Sie einen Ordner und fügen Sie",
      ),
  scans: {
    ...de.scans,
    notSaved: (why) =>
      why === null
        ? "Nicht gespeichert. Prüfen Sie die Verbindung und versuchen Sie es noch einmal."
        : de.scans.notSaved(why),
    about:
      "Ist das eingeschaltet, findet die Suche auch gescannte PDF-Dateien über die deutschen oder englischen Wörter darauf. Wenn Sie das ausschalten, werden die schon gelesenen Wörter gelöscht. Ihre Dateien bleiben, wie sie sind. Das gilt für alle im Haushalt.",
  },
  note: {
    ...de.note,
    discardFirst:
      "Verwerfen Sie diesen Entwurf, bevor Sie eine neue Notiz anfangen.",
  },
};
