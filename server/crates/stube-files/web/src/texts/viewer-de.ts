import type { ViewerTexts } from "./viewer-en.ts";

const OPEN = "Lade sie herunter, um sie zu öffnen.";

/** A file that is shown on its own, in German; `viewer-de-formal.ts` has what differs. */
export const viewer: ViewerTexts = {
  close: "Vorschau schließen",
  download: "Herunterladen",
  share: "Teilen",
  shareNamed: (name) => `„${name}“ teilen`,
  shareClose: "Schließen",
  source: "Quelltext",
  formatted: "Formatiert",
  table: "Tabelle",
  stopped: {
    unplayable: `Dieser Browser kann die Datei nicht abspielen. ${OPEN}`,
    soundOnly:
      "Dieser Browser kann von diesem Video nur den Ton abspielen. Lade es herunter, um es anzusehen.",
    lost: "Die Vorschau konnte nicht geladen werden. Versuche es noch einmal, oder lade die Datei herunter.",
    again: "Noch einmal versuchen",
  },
  unread:
    "Die Vorschau konnte nicht geladen werden. Lade die Datei herunter, um sie zu öffnen.",
  unformatted:
    "Diese Notiz ist zu lang oder zu komplex, um sie formatiert anzuzeigen. Hier steht ihr Text, wie er getippt wurde.",
  reading: "Text wird gelesen …",
  preparing: "Bild wird vorbereitet …",
  pdfFailed: `Diese PDF-Datei konnte nicht angezeigt werden. ${OPEN}`,
  tooLarge: {
    title: "Zu groß, um sie hier abzuspielen",
    video: "Zum Ansehen herunterladen",
    audio: "Zum Anhören herunterladen",
  },
  unavailable:
    "Diese Datei liegt auf einer Festplatte, die gerade nicht verfügbar ist.",
  pdfTooLarge: `Diese PDF-Datei ist zu groß, um sie hier anzuzeigen. ${OPEN}`,
  notShown: `Diese Datei lässt sich hier nicht anzeigen. ${OPEN}`,
  notInDownload: (name) =>
    `Was du zuletzt getippt hast, ist nicht gespeichert. Deshalb fehlt es, wenn du „${name}“ jetzt herunterlädst.`,
  saved: (name) => `„${name}“ wurde gespeichert.`,
};
