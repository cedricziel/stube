import type { SyncTexts } from "./sync-en.ts";

/** One and many, after "vor". */
const UNITS = {
  minute: ["Minute", "Minuten"],
  hour: ["Stunde", "Stunden"],
  day: ["Tag", "Tagen"],
} as const;

/** Which Macs keep a folder in sync, in German; `sync-de-formal.ts` has what differs. */
export const sync: SyncTexts = {
  check: "Synchronisierung prüfen",
  checking: "Synchronisierung wird geprüft …",
  report: {
    none: "Noch kein Bericht vom Computer.",
    unavailable: "Der Bericht des Computers ist nicht verfügbar.",
    checked: "Der Computer hat den Ordner vollständig geprüft.",
    conflict: "Der Computer meldet einen Konflikt.",
    pending: "Der Computer meldet ausstehende Änderungen.",
    disconnected: "Der Computer synchronisiert diesen Ordner nicht mehr.",
    unknown: "Der Stand auf dem Computer ist unbekannt.",
    received: (summary, date) => `${summary} Empfangen: ${date}.`,
    old: (detail) => `Veraltet. ${detail}`,
  },
  macs: {
    home: "Mac zu Hause",
    work: "Mac für die Arbeit",
    travel: "Mac für unterwegs",
    shared: "Gemeinsamer Mac",
    other: "Anderer Mac",
  },
  list: {
    title: "Macs für diesen Ordner",
    checking: "Macs werden geprüft …",
    unavailable: "Die Liste der Macs ist nicht verfügbar.",
    none: "Für diesen Ordner hat sich noch kein Mac gemeldet.",
    requested:
      "Das Beenden ist angefragt, aber noch nicht bestätigt. Vielleicht synchronisiert dieser Mac weiter, bis er sich meldet. Seine Kopien bleiben.",
    stopped:
      "Beendet. Dieser Mac synchronisiert den Ordner nicht mehr und behält seine Kopien.",
  },
  contact: (ago, quiet) =>
    `${quiet ? "Zurzeit kein Kontakt. " : ""}Letzter Kontakt vor ${ago === null ? "weniger als einer Minute" : `${String(ago[0])} ${UNITS[ago[1]][ago[0] === 1 ? 0 : 1]}`}.`,
  stop: {
    open: "Synchronisierung beenden …",
    openNamed: (mac) => `Synchronisierung beenden: „${mac}“`,
    title: (mac) => `Synchronisierung auf „${mac}“ beenden?`,
    about: (folder) =>
      `Nur dieser Mac wird gebeten, „${folder}“ nicht mehr zu synchronisieren. Bis ihn die Anfrage erreicht, macht er vielleicht weiter: Ein zugeklappter Mac oder einer ohne Verbindung hört auf, sobald er sich wieder meldet. Seine Kopien behält er.`,
    signOut:
      "Der Mac wird dadurch nicht abgemeldet. Das geht in den Einstellungen unter „Sitzungen und Geräte“.",
    cancel: "Abbrechen",
    stop: "Synchronisierung beenden",
    asking: (mac) => `Die Anfrage an „${mac}“ wird gesendet …`,
    already: (mac) => `„${mac}“ hatte die Synchronisierung schon beendet.`,
    asked: (mac) => `„${mac}“ wurde gebeten, die Synchronisierung zu beenden.`,
    refused: (mac) =>
      `Der Server hat die Anfrage an „${mac}“ abgelehnt. Prüfe den Stand, bevor du es noch einmal versuchst.`,
    unsure: (mac) =>
      `Es ist nicht sicher, ob die Anfrage an „${mac}“ angekommen ist. Prüfe den Stand, bevor du es noch einmal versuchst.`,
  },
};
