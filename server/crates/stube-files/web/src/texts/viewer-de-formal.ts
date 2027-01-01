import { viewer as du } from "./viewer-de.ts";
import type { ViewerTexts } from "./viewer-en.ts";

const OPEN = "Laden Sie sie herunter, um sie zu öffnen.";

/** A file that is shown on its own, in German with "Sie": only the texts that differ. */
export const viewer: ViewerTexts = {
  ...du,
  stopped: {
    ...du.stopped,
    unplayable: `Dieser Browser kann die Datei nicht abspielen. ${OPEN}`,
    soundOnly:
      "Dieser Browser kann von diesem Video nur den Ton abspielen. Laden Sie es herunter, um es anzusehen.",
    lost: "Die Vorschau konnte nicht geladen werden. Versuchen Sie es noch einmal, oder laden Sie die Datei herunter.",
  },
  unread:
    "Die Vorschau konnte nicht geladen werden. Laden Sie die Datei herunter, um sie zu öffnen.",
  pdfFailed: `Diese PDF-Datei konnte nicht angezeigt werden. ${OPEN}`,
  pdfTooLarge: `Diese PDF-Datei ist zu groß, um sie hier anzuzeigen. ${OPEN}`,
  notShown: `Diese Datei lässt sich hier nicht anzeigen. ${OPEN}`,
  notInDownload: (name) =>
    `Was Sie zuletzt getippt haben, ist nicht gespeichert. Deshalb fehlt es, wenn Sie „${name}“ jetzt herunterladen.`,
};
