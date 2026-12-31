import type { ImportTexts } from "./import-en.ts";

const items = (count: number, one: string, many: string) =>
  `${String(count)} ${count === 1 ? one : many}`;

/** Looking at a folder of another service, and copying it, in German; `import-de-formal.ts` has what differs. */
export const importing: ImportTexts = {
  title: "Vorschau für Nextcloud-Ordner",
  copyTitle: "Nextcloud-Kopie",
  archive: {
    "too-large":
      "Diese ZIP-Datei ist zu groß. Sie selbst und ihr entpackter Inhalt dürfen jeweils höchstens 64 MiB groß sein. Wähle einen kleineren Ordner und lade ihn als ZIP herunter.",
    "too-many-items":
      "Diese ZIP-Datei enthält mehr als 1.000 Objekte, Ordner mitgezählt. Wähle einen kleineren Ordner und lade ihn als ZIP herunter.",
    encrypted:
      "Diese ZIP-Datei enthält verschlüsselte Einträge. Erstelle eine unverschlüsselte ZIP-Datei mit einem Ordner und versuche es noch einmal.",
    "unsafe-path":
      "Diese ZIP-Datei enthält einen unsicheren Eintrag oder Pfad, zum Beispiel eine Verknüpfung, einen umgekehrten Schrägstrich oder „..“. Erstelle eine neue ZIP-Datei mit einem Ordner und versuche es noch einmal.",
    "ambiguous-path":
      "In dieser ZIP-Datei kommen Namen doppelt vor, oder eine Datei und ein Ordner heißen gleich. Erstelle eine neue ZIP-Datei mit einem Ordner und versuche es noch einmal.",
    "one-folder":
      "Diese ZIP-Datei muss auf der obersten Ebene genau einen Ordner enthalten. Lade diesen Ordner als ZIP herunter und versuche es noch einmal.",
    unreadable:
      "Diese ZIP-Datei konnte nicht gelesen werden. Prüfe, ob sie vollständig ist, und versuche es mit einer neuen ZIP-Datei mit einem Ordner.",
  },
  unreadable:
    "Dieser Ordner konnte nicht gelesen werden. Prüfe den Zugriff auf den Ordner und versuche es noch einmal.",
  gaps: {
    "unreadable folder": "Ordner nicht lesbar",
    "unsupported name or depth": "Name oder Tiefe nicht unterstützt",
    "name conflict": "Name kommt mehrfach vor",
    "Nextcloud client file": "Datei des Nextcloud-Programms",
    "unreadable file": "Datei nicht lesbar",
  },
  gap: (path, why) => `${path}: ${why}`,
  excluded: (count) => `Ausgelassen (${String(count)})`,
  start: {
    zip: "Wähle eine ZIP-Datei aus Nextcloud mit einem Ordner. Geprüft wird nur dieser Stand. Die ZIP-Datei und ihr Inhalt dürfen jeweils höchstens 64 MiB groß sein und höchstens 1.000 Einträge haben.",
    folder:
      "Wähle einen Ordner, den Nextcloud auf diesem Gerät synchronisiert. Mache ihn zuerst offline verfügbar. Eine ZIP-Datei aus Nextcloud, bis 64 MiB, behält auch Namen, die ein Browser aus einem Ordner nicht lesen kann.",
    local:
      "Es zählt nur, was auf diesem Gerät liegt. Freigaben, frühere Versionen und nicht synchronisierte Objekte sind nicht dabei. Hochgeladen wird erst, wenn du es bestätigst.",
    chooseZip: "ZIP wählen",
    chooseFolder: "Ordner wählen",
    reading: "Ordner wird gelesen",
    readingNow: "Ordner wird gelesen …",
  },
  found: {
    counts: (files, folders, size) =>
      `${items(files, "Datei", "Dateien")} · ${items(folders, "Ordner", "Ordner")} · ${size}`,
    about:
      "Der gewählte Ordner ist mitgezählt. Wie viel Platz in Stube frei ist, ist nicht bekannt.",
    hidden:
      "Der Browser lässt manche Namen weg, ohne sie zu nennen, zum Beispiel desktop.ini oder Namen mit : oder ?. Vergleiche die Anzahl mit Nextcloud.",
    included: "Enthaltene Objekte",
    copyFor: (person) =>
      `Kopiert wird nach „Eigene Dateien“, in den privaten Bereich von ${person}. Vorhandene Dateien bleiben unverändert. Dieses Gerät merkt sich den Fortschritt, bis alles kopiert ist.`,
    inApp: "Verwende ein Gerät, das nur du benutzt.",
    inBrowser: "Verwende ein Browserprofil, das nur du benutzt.",
    who: "Konto und Haushalt",
    account: (id) => `Konto ${id}`,
    household: (id) => `Haushalt ${id}`,
    trial: (folder) => `${folder} Probekopie`,
    name: "Neuer Ordner in „Eigene Dateien“",
    badName: "Gib einen gültigen Ordnernamen ein.",
    copy: "In „Eigene Dateien“ kopieren",
  },
  copy: {
    home: "Eigene Dateien",
    kept: "Auf diesem Gerät ist eine angefangene Kopie gespeichert. Setze sie nur fort, wenn es dieselbe Quelle ist. Den Fortschritt zu verwerfen, ändert auf beiden Seiten nichts.",
    progress: (done, all, excluded) =>
      `${String(done)} von ${String(all)} geprüft · ${String(excluded)} ausgelassen`,
    now: "Wird kopiert und geprüft",
    nowLong: "Wird kopiert und geprüft …",
    stopped: (why) => `Das Kopieren wurde angehalten. ${why}`,
    againZip:
      "Beim Schließen bleiben die bisherigen Kopien. Wähle zum Fortsetzen dieselbe ZIP-Datei und dasselbe Ziel.",
    againFolder:
      "Beim Schließen bleiben die bisherigen Kopien. Wähle zum Fortsetzen denselben Ordner und dasselbe Ziel.",
    items: "Fortschritt im Einzelnen",
    item: (path, state) => `${path}: ${state}`,
    verified: "geprüft",
    checking: "wird geprüft",
    unverified: "nicht geprüft",
    remaining: "steht noch aus",
    forget: "Fortschritt verwerfen",
    open: "In „Dateien“ öffnen",
    resume: "Kopieren fortsetzen",
    retry: "Noch einmal versuchen",
  },
  stop: "Anhalten",
  close: "Schließen",
  problems: {
    taken:
      "Der Name ist schon vergeben. Schließe die Vorschau und öffne sie noch einmal mit einem anderen Ziel.",
    busy: "Ein anderes Fenster hat dieses Ziel benutzt. Schließe die Vorschau und öffne sie noch einmal.",
    damaged:
      "Der gespeicherte Fortschritt ist beschädigt. Sieh in „Dateien“ nach und verwirf ihn, bevor du neu anfängst.",
    storage:
      "Erlaube dem Browser, Daten zu speichern, und sorge für genug Platz. Verwende ein Browserprofil, das nur du benutzt.",
    expired:
      "Zum Fortsetzen ist es zu spät. Sieh in „Dateien“ nach und wähle ein neues Ziel.",
    session: "Melde dich wieder mit dem ursprünglichen Konto und Haushalt an.",
    changed:
      "Die Quelle hat sich geändert oder konnte nicht gelesen werden. Öffne die Vorschau noch einmal.",
    mismatch:
      "Die Prüfung ist fehlgeschlagen. Behalte beide Kopien und öffne die Vorschau noch einmal.",
    other:
      "Prüfe den Zugriff, die Freigaben und die Verbindung. Bisherige Kopien sind jetzt vielleicht für andere sichtbar.",
  },
};
