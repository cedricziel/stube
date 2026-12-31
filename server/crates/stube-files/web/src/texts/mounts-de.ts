import type { MountsTexts } from "./mounts-en.ts";

const items = (count: number, shown: string): string =>
  `${shown} ${count === 1 ? "Objekt" : "Objekte"}`;

/**
 * Folders on the server's own disks in German; `mounts-de-formal.ts` has what differs. A "Scan" is
 * a scanned letter in Files, so the server reads a disk: "einlesen".
 */
export const mounts: MountsTexts = {
  intro:
    "Das sind Ordner auf den Festplatten des Servers. Du kannst die Dateien darin öffnen und herunterladen. „Dateien“ ändert auf der Festplatte nie etwas.",
  none: {
    title: "Keine Ordner zum Verbinden",
    about:
      "Hier steht ein Ordner von den Festplatten des Servers, sobald die Person, die den Server betreibt, ihn diesem Haushalt anbietet.",
  },
  attached: "Verbundene Ordner",
  ready: "Bereit zum Verbinden",
  in: (place) => `In „${place}“`,
  inLocked: "An einem Ort, den du nicht öffnen kannst",
  state: {
    soon: "Wird gleich eingelesen",
    scanning: (count, shown) =>
      count > 0
        ? `Wird eingelesen · bisher ${items(count, shown)}`
        : "Wird eingelesen",
    detaching: (count, shown) =>
      count > 0
        ? `Wird getrennt · noch ${items(count, shown)}`
        : "Wird getrennt",
    unavailable: "Nicht verfügbar",
    held: "Wartet auf dich",
    ready: (count, shown, date) =>
      `${items(count, shown)}${date === null ? "" : ` · Eingelesen: ${date}`}`,
  },
  advice: {
    held: (count, shown) =>
      count === 1
        ? "Beim Einlesen fehlte 1 Objekt auf der Festplatte. Es bleibt in der Liste, bis du bestätigst."
        : `Beim Einlesen fehlten ${items(count, shown)} auf der Festplatte. Sie bleiben in der Liste, bis du bestätigst.`,
    remove: (count, shown) => `${items(count, shown)} entfernen`,
    unfinished:
      "Der Ordner wurde zuletzt nicht ganz eingelesen. Neue und geänderte Dateien fehlen vielleicht.",
    notOffered:
      "Dieser Ordner wird deinem Haushalt nicht mehr angeboten. Wende dich an die Person, die den Server betreibt, oder trenne den Ordner.",
    serverFolder:
      "Die Person, die den Server betreibt, muss dafür einen anderen Ordner wählen. Bis dahin lässt sich dieser hier nicht öffnen. Wende dich an sie, oder trenne den Ordner.",
    replaced:
      "An dieser Stelle ist jetzt eine andere Festplatte. „Dateien“ verwendet sie erst, wenn du zustimmst.",
    useNew: "Neue Festplatte verwenden",
    empty: (count, shown) =>
      `Der Ordner ist jetzt leer, enthielt aber ${items(count, shown)}. Wahrscheinlich ist seine Festplatte nicht angeschlossen. Schließe sie an und prüfe dann noch einmal.`,
    unreadable:
      "Der Server kann den Ordner nicht lesen. Vielleicht antwortet die Festplatte nicht, oder der Server darf sie nicht lesen.",
    missing:
      "Der Ordner ist nicht da. Vielleicht ist seine Festplatte aus oder nicht angeschlossen. Schließe sie an und prüfe dann noch einmal.",
    back: "Der Ordner ist wieder da. Prüfe noch einmal, um ihn jetzt zu verwenden.",
    check: "Noch einmal prüfen",
  },
  leftOut: (list) => `Nicht dabei: ${list}.`,
  kinds: {
    link: ["Verknüpfung", "Verknüpfungen"],
    otherDisk: [
      "Ordner auf einer anderen Festplatte",
      "Ordner auf anderen Festplatten",
    ],
    name: ["unlesbarer Name", "unlesbare Namen"],
    deep: ["zu tief verschachteltes Objekt", "zu tief verschachtelte Objekte"],
    special: ["besondere Datei", "besondere Dateien"],
  },
  reading: "Für „Fotos“ und „Musik“ lesen",
  readingAbout:
    "Diese Apps suchen hier im Hintergrund nach Fotos und Musiktiteln.",
  readingKept: (name, why) =>
    `Das Lesen von „${name}“ wurde nicht geändert. ${why === null ? "Prüfe die Verbindung und versuche es noch einmal." : `Der Server meldet: „${why}“`}`,
  of: (action, name) => `${action}: „${name}“`,
  scan: "Neu einlesen",
  scanned: (name) => `„${name}“ wird eingelesen.`,
  upToDate: (name) => `„${name}“ ist auf dem neuesten Stand.`,
  notReady: (name) => `„${name}“ ist noch nicht verfügbar.`,
  notScanned: (name) => `„${name}“ konnte nicht eingelesen werden.`,
  refused: (why) => `Der Server meldet: „${why}“`,
  detach: {
    open: "Trennen …",
    detach: "Trennen",
    title: (name) => `„${name}“ trennen?`,
    about:
      "Der Ordner verschwindet für alle aus „Dateien“ und aus den Apps, die seine Dateien anzeigen. Freigaben und Links zu seinen Dateien funktionieren dann nicht mehr.",
    stays: "Die Dateien auf der Festplatte bleiben, wie sie sind.",
    lost: "Für diese Dateien gehen Favoriten und Plätze in Alben verloren, auch wenn du den Ordner wieder verbindest.",
    failed: (name, why) =>
      `„${name}“ wurde nicht getrennt. ${why === null ? "Prüfe die Verbindung und versuche es noch einmal." : `Der Server meldet: „${why}“`}`,
  },
  empty: {
    open: "Leeren Ordner verwenden …",
    use: "Leeren Ordner verwenden",
    title: "Leeren Ordner verwenden?",
    about:
      "Bestätige das nur, wenn der Ordner leer sein soll. Wenn nur seine Festplatte nicht angeschlossen ist, schließe sie an und prüfe dann noch einmal.",
    after: (name) =>
      `Was „Dateien“ noch aus „${name}“ anzeigt, verschwindet nach dem Einlesen aus der Liste.`,
  },
  attach: {
    open: "Verbinden …",
    attach: "Verbinden",
    title: (name) => `„${name}“ verbinden`,
    about:
      "„Dateien“ zeigt den Ordner an und ändert auf der Festplatte nie etwas.",
    name: "Name in „Dateien“",
    choose: "Wähle, wo der Ordner erscheinen soll.",
    onlyYou:
      "In „Eigene Dateien“ siehst nur du diese Dateien, außer wenn der gewählte Ordner geteilt ist.",
    everyone: (space) =>
      `Alle, die ${space === null ? "diesen Bereich" : `„${space}“`} öffnen können, sehen diese Dateien.`,
    taken: (folder) => `In „${folder}“ gibt es diesen Namen schon.`,
    done: (name) =>
      `„${name}“ ist verbunden. Die Dateien erscheinen, während der Ordner eingelesen wird.`,
  },
  banner: {
    folder: "Serverordner",
    gone: "Die Festplatte dieses Ordners ist nicht verfügbar.",
    lastKnown: "Du siehst, was zuletzt darin war.",
  },
};
