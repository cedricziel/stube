import { importing as du } from "./import-de.ts";
import type { ImportTexts } from "./import-en.ts";

/** Looking at a folder of another service, and copying it, in German with "Sie": only the texts that differ. */
export const importing: ImportTexts = {
  ...du,
  archive: {
    "too-large":
      "Diese ZIP-Datei ist zu groß. Sie selbst und ihr entpackter Inhalt dürfen jeweils höchstens 64 MiB groß sein. Wählen Sie einen kleineren Ordner und laden Sie ihn als ZIP herunter.",
    "too-many-items":
      "Diese ZIP-Datei enthält mehr als 1.000 Objekte, Ordner mitgezählt. Wählen Sie einen kleineren Ordner und laden Sie ihn als ZIP herunter.",
    encrypted:
      "Diese ZIP-Datei enthält verschlüsselte Einträge. Erstellen Sie eine unverschlüsselte ZIP-Datei mit einem Ordner und versuchen Sie es noch einmal.",
    "unsafe-path":
      "Diese ZIP-Datei enthält einen unsicheren Eintrag oder Pfad, zum Beispiel eine Verknüpfung, einen umgekehrten Schrägstrich oder „..“. Erstellen Sie eine neue ZIP-Datei mit einem Ordner und versuchen Sie es noch einmal.",
    "ambiguous-path":
      "In dieser ZIP-Datei kommen Namen doppelt vor, oder eine Datei und ein Ordner heißen gleich. Erstellen Sie eine neue ZIP-Datei mit einem Ordner und versuchen Sie es noch einmal.",
    "one-folder":
      "Diese ZIP-Datei muss auf der obersten Ebene genau einen Ordner enthalten. Laden Sie diesen Ordner als ZIP herunter und versuchen Sie es noch einmal.",
    unreadable:
      "Diese ZIP-Datei konnte nicht gelesen werden. Prüfen Sie, ob sie vollständig ist, und versuchen Sie es mit einer neuen ZIP-Datei mit einem Ordner.",
  },
  unreadable:
    "Dieser Ordner konnte nicht gelesen werden. Prüfen Sie den Zugriff auf den Ordner und versuchen Sie es noch einmal.",
  start: {
    ...du.start,
    zip: "Wählen Sie eine ZIP-Datei aus Nextcloud mit einem Ordner. Geprüft wird nur dieser Stand. Die ZIP-Datei und ihr Inhalt dürfen jeweils höchstens 64 MiB groß sein und höchstens 1.000 Einträge haben.",
    folder:
      "Wählen Sie einen Ordner, den Nextcloud auf diesem Gerät synchronisiert. Machen Sie ihn zuerst offline verfügbar. Eine ZIP-Datei aus Nextcloud, bis 64 MiB, behält auch Namen, die ein Browser aus einem Ordner nicht lesen kann.",
    local:
      "Es zählt nur, was auf diesem Gerät liegt. Freigaben, frühere Versionen und nicht synchronisierte Objekte sind nicht dabei. Hochgeladen wird erst, wenn Sie es bestätigen.",
  },
  found: {
    ...du.found,
    hidden:
      "Der Browser lässt manche Namen weg, ohne sie zu nennen, zum Beispiel desktop.ini oder Namen mit : oder ?. Vergleichen Sie die Anzahl mit Nextcloud.",
    inApp: "Verwenden Sie ein Gerät, das nur Sie benutzen.",
    inBrowser: "Verwenden Sie ein Browserprofil, das nur Sie benutzen.",
    badName: "Geben Sie einen gültigen Ordnernamen ein.",
  },
  copy: {
    ...du.copy,
    kept: "Auf diesem Gerät ist eine angefangene Kopie gespeichert. Setzen Sie sie nur fort, wenn es dieselbe Quelle ist. Den Fortschritt zu verwerfen, ändert auf beiden Seiten nichts.",
    againZip:
      "Beim Schließen bleiben die bisherigen Kopien. Wählen Sie zum Fortsetzen dieselbe ZIP-Datei und dasselbe Ziel.",
    againFolder:
      "Beim Schließen bleiben die bisherigen Kopien. Wählen Sie zum Fortsetzen denselben Ordner und dasselbe Ziel.",
  },
  problems: {
    taken:
      "Der Name ist schon vergeben. Schließen Sie die Vorschau und öffnen Sie sie noch einmal mit einem anderen Ziel.",
    busy: "Ein anderes Fenster hat dieses Ziel benutzt. Schließen Sie die Vorschau und öffnen Sie sie noch einmal.",
    damaged:
      "Der gespeicherte Fortschritt ist beschädigt. Sehen Sie in „Dateien“ nach und verwerfen Sie ihn, bevor Sie neu anfangen.",
    storage:
      "Erlauben Sie dem Browser, Daten zu speichern, und sorgen Sie für genug Platz. Verwenden Sie ein Browserprofil, das nur Sie benutzen.",
    expired:
      "Zum Fortsetzen ist es zu spät. Sehen Sie in „Dateien“ nach und wählen Sie ein neues Ziel.",
    session:
      "Melden Sie sich wieder mit dem ursprünglichen Konto und Haushalt an.",
    changed:
      "Die Quelle hat sich geändert oder konnte nicht gelesen werden. Öffnen Sie die Vorschau noch einmal.",
    mismatch:
      "Die Prüfung ist fehlgeschlagen. Behalten Sie beide Kopien und öffnen Sie die Vorschau noch einmal.",
    other:
      "Prüfen Sie den Zugriff, die Freigaben und die Verbindung. Bisherige Kopien sind jetzt vielleicht für andere sichtbar.",
  },
};
