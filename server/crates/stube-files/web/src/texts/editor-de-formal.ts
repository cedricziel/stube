import { editor as du } from "./editor-de.ts";
import type { EditorTexts } from "./editor-en.ts";

/** The dialog that edits one note in Files in German with "Sie": only the texts that differ. */
export const editor: EditorTexts = {
  ...du,
  refused: {
    ...du.refused,
    notNote: du.refused.notNote.replace("Wähle", "Wählen Sie"),
    notPicture: du.refused.notPicture.replace("Wähle", "Wählen Sie"),
  },
  about: {
    updates: (name) =>
      `„Notiz speichern“ ändert „${name}“. Das passiert auch, wenn Sie den Editor schließen oder verlassen. Hat jemand anderes die Notiz inzwischen geändert, wird nichts überschrieben, und Ihr Text wird als eigene Datei gespeichert. „Kopie speichern“ lässt „${name}“ unverändert.`,
    creates: (place) =>
      du.about
        .creates(place)
        .replace(
          "wenn du „Notiz erstellen“ wählst",
          "wenn Sie „Notiz erstellen“ wählen",
        ),
    uploads: du.about.uploads,
    lasts: (window) =>
      `Nicht gespeicherte Änderungen bleiben nur, bis Sie ${window ? "dieses Fenster schließen" : "diese Notiz verlassen"}.`,
  },
  createdEarlier: (name, folder) =>
    `Die erste Fassung von „${name}“ liegt schon in „${folder}“. „Notiz erstellen“ speichert Ihre Änderungen als eigene Kopie.`,
  queued: (created) =>
    `${created ? "Die Notiz" : "Die Kopie"} wird hochgeladen. Unter „Uploads“ sehen Sie, wie weit das ist, und können es noch einmal versuchen.`,
  discard: {
    ...du.discard,
    sure: (folder) =>
      folder
        ? du.discard.sure(true)
        : "Diesen Entwurf verwerfen? Die Datei auf Ihrem Gerät bleibt unverändert.",
  },
  device: {
    ...du.device,
    changed:
      "Die Kopie auf diesem Gerät wurde geändert. Schließen Sie den Editor und öffnen Sie ihn wieder.",
    notUnlocked:
      "Der Entwurf konnte nicht entsperrt werden. Prüfen Sie die Passphrase und den Ordner.",
    notReplaced:
      "Die Kopie konnte nicht ersetzt werden. Ihre bisherige Kopie und deren Passphrase sind unverändert.",
    failed:
      "Die Kopie auf diesem Gerät konnte nicht geändert werden. Prüfen Sie den Speicherplatz und öffnen Sie den Editor noch einmal.",
    other:
      "Für diesen Ordner gibt es eine gesperrte Kopie. Sie bleibt unverändert, auch wenn Sie diesen Entwurf bearbeiten oder verwerfen.",
    lockAbout:
      "Verwenden Sie eine lange Passphrase, die Sie sonst nirgends benutzen. Sie lässt sich nicht zurücksetzen. Gespeichert wird nur diese Notiz, ohne die Karte.",
  },
};
