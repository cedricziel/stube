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
  note: {
    ...de.note,
    discardFirst:
      "Verwerfen Sie diesen Entwurf, bevor Sie eine neue Notiz anfangen.",
  },
};
