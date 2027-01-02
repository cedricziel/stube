import { upload } from "./upload-de.ts";
import type { BillsTexts } from "./bills-en.ts";

/** Bills that only this person can read, in German; `bills-de-formal.ts` has what differs. */
export const bills: BillsTexts = {
  title: "Private Rechnungen",
  about:
    "Der Text deiner Rechnungen bleibt auf diesem Gerät. Wähle nur einen age-Schlüssel, den du allein für Rechnungen verwendest, und nur, wenn du diesem Stube-Server vertraust.",
  close: "Schließen",
  key: "Schlüssel für Rechnungen",
  makeKey: "Schlüssel erstellen",
  keyAbout:
    "Speichere den Schlüssel nur an einem privaten Ort, der nicht synchronisiert wird. Wer diesen Schlüssel und deine Dateien hat, kann deine Rechnungen lesen. Bewahre eine Kopie an einem anderen Ort auf.",
  downloadKey: "Neuen privaten Schlüssel herunterladen",
  keyMade: "Wähle jetzt den heruntergeladenen Schlüssel, um ihn zu verwenden.",
  keyFailed: "Auf diesem Gerät konnte kein Schlüssel erstellt werden.",
  importScan: "Scan importieren",
  savedIn: (folder) => `Gespeichert in „Eigene Dateien/${folder}“`,
  phrase: "Wörter auf der Rechnung",
  find: "Auf diesem Gerät suchen",
  incomplete:
    "Die Suche ist nicht vollständig. Einige Rechnungen konnten nicht gelesen werden.",
  none: "Keine Treffer in den lesbaren Rechnungen.",
  unread:
    "Die Rechnung konnte nicht gelesen werden. Prüfe deinen Schlüssel und ob du „Eigene Dateien“ öffnen kannst.",
  of: (action, supplier) => `${action}: „${supplier}“`,
  download: "Original herunterladen",
  save: "Verschlüsseltes Original speichern",
  saved: "Das verschlüsselte Original wurde gespeichert.",
  notSaved: "Speichern abgebrochen.",
  share: "Entschlüsseltes Original teilen",
  shareAbout:
    "Im entschlüsselten Foto kann stehen, wo es aufgenommen wurde. Wähle beim Teilen ein privates Ziel.",
  notShared: "Teilen abgebrochen.",
  shareFailed:
    "Das Teilen-Menü konnte nicht geöffnet werden. Versuche es noch einmal.",
  scan: {
    photo: "Foto der Rechnung",
    about:
      "Wähle ein JPEG oder PNG mit höchstens 20 MiB. Dieses Gerät kann nur englischen Text erkennen. Anderen Text gibst du unten selbst ein.",
    tooLarge: "Wähle ein Foto mit höchstens 20 MiB.",
    recognize: "Auf diesem Gerät erkennen",
    stop: "Erkennung abbrechen",
    nothing:
      "Es wurde kein Text erkannt. Versuche es mit einem schärferen Bild oder gib die Wörter selbst ein.",
    text: "Erkannter Text",
    review: "Auf diesem Gerät prüfen",
    supplier: "Absender",
    encrypted:
      "In „Eigene Dateien“ kommen nur das verschlüsselte Foto und der verschlüsselte Text. Bewahre eine Kopie deines Schlüssels auf.",
    save: "Rechnung verschlüsselt speichern",
    full: (problem) => upload.noSpace(problem),
    part: (folder) =>
      `Vielleicht liegt in „Eigene Dateien/${folder}“ nur ein Teil der Rechnung. Sieh dort nach. Wenn du noch einmal speicherst, entsteht ein neuer Ordner.`,
    failed:
      "Prüfe das Bild, den Schlüssel und ob nur du „Eigene Dateien“ öffnen kannst.",
    back: "Zurück",
  },
};
