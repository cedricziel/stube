import { requests as du } from "./requests-de.ts";
import type { RequestsTexts } from "./requests-en.ts";

/** Links with which other people send files, in German with "Sie": only the texts that differ. */
export const requests: RequestsTexts = {
  ...du,
  once: "Kopieren Sie diesen Link, bevor Sie das Fenster schließen. Er wird nur einmal angezeigt.",
  notCopied:
    "Der Link konnte nicht kopiert werden. Markieren Sie ihn und kopieren Sie ihn selbst.",
  notCreated:
    "Die Anfrage konnte nicht erstellt werden. Prüfen Sie, ob Sie diesen Ordner ändern und teilen können.",
  unread:
    "Frühere Anfragen konnten nicht geladen werden. Öffnen Sie „Dateianfragen“ noch einmal, um es wieder zu versuchen.",
  notEnded:
    "Die Anfrage konnte nicht beendet werden. Öffnen Sie „Dateianfragen“ noch einmal, um zu sehen, ob sie noch läuft.",
};
