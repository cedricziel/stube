import { upload } from "./upload-de-formal.ts";
import { bills as du } from "./bills-de.ts";
import type { BillsTexts } from "./bills-en.ts";

/** Bills that only this person can read, in German with "Sie": only the texts that differ. */
export const bills: BillsTexts = {
  ...du,
  about:
    "Der Text Ihrer Rechnungen bleibt auf diesem Gerät. Wählen Sie nur einen age-Schlüssel, den Sie allein für Rechnungen verwenden, und nur, wenn Sie diesem Stube-Server vertrauen.",
  keyAbout:
    "Speichern Sie den Schlüssel nur an einem privaten Ort, der nicht synchronisiert wird. Wer diesen Schlüssel und Ihre Dateien hat, kann Ihre Rechnungen lesen. Bewahren Sie eine Kopie an einem anderen Ort auf.",
  keyMade:
    "Wählen Sie jetzt den heruntergeladenen Schlüssel, um ihn zu verwenden.",
  unread:
    "Die Rechnung konnte nicht gelesen werden. Prüfen Sie Ihren Schlüssel und ob Sie „Eigene Dateien“ öffnen können.",
  shareAbout:
    "Im entschlüsselten Foto kann stehen, wo es aufgenommen wurde. Wählen Sie beim Teilen ein privates Ziel.",
  shareFailed:
    "Das Teilen-Menü konnte nicht geöffnet werden. Versuchen Sie es noch einmal.",
  scan: {
    ...du.scan,
    about:
      "Wählen Sie ein JPEG oder PNG mit höchstens 20 MiB. Dieses Gerät kann nur englischen Text erkennen. Anderen Text geben Sie unten selbst ein.",
    tooLarge: "Wählen Sie ein Foto mit höchstens 20 MiB.",
    nothing:
      "Es wurde kein Text erkannt. Versuchen Sie es mit einem schärferen Bild oder geben Sie die Wörter selbst ein.",
    encrypted:
      "In „Eigene Dateien“ kommen nur das verschlüsselte Foto und der verschlüsselte Text. Bewahren Sie eine Kopie Ihres Schlüssels auf.",
    full: (problem) => upload.noSpace(problem),
    part: (folder) =>
      `Vielleicht liegt in „Eigene Dateien/${folder}“ nur ein Teil der Rechnung. Sehen Sie dort nach. Wenn Sie noch einmal speichern, entsteht ein neuer Ordner.`,
    failed:
      "Prüfen Sie das Bild, den Schlüssel und ob nur Sie „Eigene Dateien“ öffnen können.",
  },
};
