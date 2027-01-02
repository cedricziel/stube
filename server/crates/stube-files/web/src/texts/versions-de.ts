import { upload } from "./upload-de.ts";
import type { VersionsTexts } from "./versions-en.ts";

/** The earlier saves of a file in German with "du"; `versions-de-formal.ts` has what differs. */
export const versions: VersionsTexts = {
  title: "Versionen",
  one: "Version",
  previous: "Vorherige Version",
  loading: "Versionen werden geladen",
  close: "Schließen",
  cancel: "Abbrechen",
  back: "Zurück",
  tryAgain: "Noch einmal versuchen",
  refresh: "Versionen neu laden",
  more: "Weitere Versionen anzeigen",
  now: "Jetzt",
  show: "Ansehen",
  showOf: (what) => `Ansehen: ${what}`,
  kept: "Alle Versionen bleiben erhalten und brauchen Speicherplatz.",
  keptOne: "In Dateien bleibt eine vorherige Version erhalten.",
  none: "Noch keine früheren Versionen.",
  noPrevious: "Noch keine vorherige Version.",
  nothing: "Es gibt keine Versionen dieser Notiz, die du sehen kannst.",
  saved: "Gespeichert",
  savedAt: (date, by) => `Gespeichert: ${date}${by ? `, von ${by}` : ""}`,
  replacedAt: (date) => `Ersetzt: ${date}`,
  left: "einer Person, die nicht mehr dabei ist",
  today: "Heute",
  sitting: (when, by) => (by ? `${when}, von ${by}` : when),
  until: (date) => `Bis ${date}`,
  saves: (count) => `${String(count)}-mal gespeichert`,
  savesOf: (sitting) => `Gespeichert: ${sitting}`,
  before: (saved) => `Davor: ${saved}`,
  restore: {
    action: "Wiederherstellen",
    previous: "Vorherige Version wiederherstellen",
    undo: "Wiederherstellen rückgängig machen",
    askPrevious: "Vorherige Version wiederherstellen?",
    askUndo: "Dieses Wiederherstellen rückgängig machen?",
    about: [
      "Nach dem Wiederherstellen sehen alle diese Version, die Zugriff haben auf",
      ". Der jetzige Inhalt bleibt als Version erhalten.",
    ],
    aboutPrevious: [
      "Nach dem Wiederherstellen sehen alle diesen Inhalt, die Zugriff haben auf",
      ". Der jetzige Inhalt wird zur vorherigen Version.",
    ],
    done: "Die Version ist wiederhergestellt.",
    donePrevious: "Die vorherige Version ist wiederhergestellt.",
    undone: "Das Wiederherstellen ist rückgängig gemacht.",
  },
  problems: {
    gone: "Die Versionen sind nicht mehr verfügbar.",
    unread: "Die früheren Versionen konnten nicht geladen werden.",
    moreUnread: "Weitere Versionen konnten nicht geladen werden.",
    changed:
      "Die Datei wurde geändert. Lade die Versionen neu, bevor du eine wiederherstellst.",
    full: (problem) =>
      `${
        problem.extensions["scope"] === undefined
          ? "Der Speicherplatz ist voll."
          : upload.noSpace(problem)
      } Es wurde nichts geändert.`,
    unsure:
      "Das Wiederherstellen wurde nicht bestätigt. Versuche es noch einmal.",
  },
  text: {
    label: "Text dieser Version",
    loading: "Version wird geladen",
    gone: "Diese Version ist nicht mehr verfügbar.",
    unread: "Diese Version konnte nicht geladen werden.",
    notShown:
      "Diese Version lässt sich hier nicht anzeigen. Wiederherstellen kannst du sie trotzdem.",
    empty: "Diese Version ist leer.",
  },
};
