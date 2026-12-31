import type { EditorTexts } from "./editor-en.ts";

const at = (place: string | null): string =>
  place === null ? "in „Eigene Dateien“ im Ordner „Notes“" : `in „${place}“`;

/** The dialog that edits one note in Files in German; `editor-de-formal.ts` has what differs. */
export const editor: EditorTexts = {
  title: "Notiz offline bearbeiten",
  map: "Karte oder Foto",
  file: "Markdown-Datei",
  close: "Schließen",
  refused: {
    tooLong: "Diese Notiz ist größer als 1 MiB.",
    notNote:
      "Wähle eine Datei mit der Endung .md oder .markdown, die höchstens 1 MiB groß ist.",
    notText: "Die Datei konnte nicht als Markdown in UTF-8 gelesen werden.",
    notPicture:
      "Wähle ein Bild als PNG, JPEG, GIF, WebP oder AVIF, das höchstens 16 MiB groß ist.",
    empty:
      "Eine leere Notiz wird nicht gespeichert. Die Notiz behält ihren bisherigen Text.",
    alone: "Dieser Text lässt sich nur als eigene Datei speichern.",
  },
  about: {
    updates: (name) =>
      `„Notiz speichern“ ändert „${name}“. Das passiert auch, wenn du den Editor schließt oder verlässt. Hat jemand anderes die Notiz inzwischen geändert, wird nichts überschrieben, und dein Text wird als eigene Datei gespeichert. „Kopie speichern“ lässt „${name}“ unverändert.`,
    creates: (place) =>
      `Die Notiz wird ${at(place)} gespeichert, wenn du „Notiz erstellen“ wählst. Gibt es den Namen schon, bleiben beide Dateien erhalten.`,
    uploads: (place) =>
      `Nur die Notiz wird hochgeladen und ${at(place)} als eigene Kopie gespeichert.`,
    lasts: (window) =>
      `Nicht gespeicherte Änderungen bleiben nur, bis du ${window ? "dieses Fenster schließt" : "diese Notiz verlässt"}.`,
  },
  save: "Notiz speichern",
  copy: "Kopie speichern",
  copyHome: "Kopie in „Notes“ speichern",
  create: "Notiz erstellen",
  upload: "Kopie hochladen",
  created: (name, folder) => `„${name}“ wurde in „${folder}“ erstellt.`,
  createdUpdates: (name, folder) =>
    `„${name}“ wurde in „${folder}“ erstellt. „Notiz speichern“ ändert ab jetzt diese Datei.`,
  createdEarlier: (name, folder) =>
    `Die erste Fassung von „${name}“ liegt schon in „${folder}“. „Notiz erstellen“ speichert deine Änderungen als eigene Kopie.`,
  queued: (created) =>
    `${created ? "Die Notiz" : "Die Kopie"} wird hochgeladen. Unter „Uploads“ siehst du, wie weit das ist, und kannst es noch einmal versuchen.`,
  discard: {
    draft: "Entwurf verwerfen",
    sure: (folder) =>
      `Diesen Entwurf verwerfen? ${folder ? "Dateien, die schon im Ordner liegen, bleiben unverändert." : "Die Datei auf deinem Gerät bleibt unverändert."}`,
    keep: "Weiter bearbeiten",
    yes: "Verwerfen",
  },
  device: {
    offline:
      "Kopien auf diesem Gerät gibt es erst, wenn die Verbindung wieder da ist.",
    again: "Noch einmal versuchen",
    unavailable: "Der Speicher dieses Geräts ist nicht verfügbar.",
    changed:
      "Die Kopie auf diesem Gerät wurde geändert. Schließe den Editor und öffne ihn wieder.",
    notUnlocked:
      "Der Entwurf konnte nicht entsperrt werden. Prüfe die Passphrase und den Ordner.",
    notReplaced:
      "Die Kopie konnte nicht ersetzt werden. Deine bisherige Kopie und ihre Passphrase sind unverändert.",
    failed:
      "Die Kopie auf diesem Gerät konnte nicht geändert werden. Prüfe den Speicherplatz und öffne den Editor noch einmal.",
    removeSure:
      "Die gesperrte Kopie für diesen Ordner von diesem Gerät entfernen?",
    removeYes: "Kopie entfernen",
    remove: "Gesperrte Kopie entfernen",
    removed: "Die gesperrte Kopie wurde entfernt.",
    cancel: "Abbrechen",
    other:
      "Für diesen Ordner gibt es eine gesperrte Kopie. Sie bleibt unverändert, auch wenn du diesen Entwurf bearbeitest oder verwirfst.",
    update: "Gesperrte Kopie aktualisieren",
    passphrase: "Passphrase für den Entwurf",
    unlockAbout: "Entsperrt die Kopie für diesen Ordner.",
    lockAbout:
      "Verwende eine lange Passphrase, die du sonst nirgends benutzt. Sie lässt sich nicht zurücksetzen. Gespeichert wird nur diese Notiz, ohne die Karte.",
    replace: "Kopie ersetzen",
    unlock: "Entwurf entsperren",
    lock: "Entwurf sperren",
    keep: "Auf diesem Gerät behalten",
    working: "Die Kopie auf diesem Gerät wird bearbeitet …",
    saved: "Die gesperrte Kopie ist auf diesem Gerät gespeichert.",
    later: "Spätere Änderungen sind nicht gespeichert.",
  },
};
