import type { FrameTexts } from "./frame-en.ts";

const items = (count: number): string =>
  count === 1 ? "1 Element" : `${String(count)} Elemente`;
/** One item by its name, or how many. */
const what = (name: string | undefined, count: number): string =>
  count === 1 && name !== undefined ? `„${name}“` : items(count);
const is = (count: number): string => (count === 1 ? "ist" : "sind");
const was = (count: number): string => (count === 1 ? "wurde" : "wurden");
const to = (folder: string | undefined): string =>
  folder === undefined ? "in diesen Ordner" : `nach „${folder}“`;
const could = (count: number): string => (count === 1 ? "konnte" : "konnten");

/** The window of Files around its lists in German with "du"; `frame-de-formal.ts` has what differs. */
export const frame: FrameTexts = {
  loading: "Wird geladen",
  tryAgain: "Noch einmal versuchen",
  cancel: "Abbrechen",
  back: "Zurück",
  upFolder: "Eine Ebene höher",
  tools: {
    view: "Ansicht",
    more: "Mehr",
    add: "Hinzufügen",
    upload: "Hochladen",
    openWith: "Öffnen mit",
    search: "Dateien suchen",
    details: "Details",
    list: "Als Liste anzeigen",
    grid: "Als Raster anzeigen",
    newFolder: "Neuer Ordner",
    newNote: "Neue Notiz",
    uploadFiles: "Dateien hochladen",
    uploadFolder: "Ordner hochladen",
    paperwork: "Unterlagen hinzufügen",
    preview: "Vorschau für Nextcloud-Ordner",
    offlineNote: "Notiz offline bearbeiten",
    editNote: "Notiz bearbeiten",
    resumeNote: "Notiz fortsetzen",
    bills: "Private Rechnungen",
    requests: "Dateianfragen",
    scans: "Scans lesen",
    exportFolder: "Ordner exportieren …",
    download: "Als ZIP herunterladen",
  },
  pages: {
    paperwork: "„Unterlagen hinzufügen“",
    preview: "Die Ordnervorschau",
    bills: "„Private Rechnungen“",
    requests: "„Dateianfragen“",
    unopened: (page) =>
      `${page} konnte nicht geöffnet werden. Prüfe die Verbindung und versuche es noch einmal.`,
  },
  dialogs: {
    create: "Erstellen",
    write: "Notiz schreiben",
    rename: "Umbenennen",
  },
  summary: {
    items: (count, more) =>
      `${String(count)}${more ? "+" : ""} ${count === 1 && !more ? "Element" : "Elemente"}`,
    selected: (count) => `${String(count)} ausgewählt`,
    gathering: (count) =>
      `Alle Elemente werden geladen, bisher ${String(count)}`,
    trashing: (count) =>
      `${String(count)} Elemente werden in den Papierkorb gelegt`,
  },
  actionsFor: (name, count) =>
    `Aktionen für ${name ?? `${String(count)} Elemente`}`,
  previewOf: (name) => `Vorschau von ${name}`,
  unopened: (name) => `„${name}“ konnte nicht geöffnet werden.`,
  unsorted: "Der Ordner konnte nicht sortiert werden.",
  noHome: {
    title: "Kein Ordner für eigene Dateien",
    detail:
      "Dieses Konto hat in diesem Haushalt keinen Ordner für eigene Dateien.",
  },
  unread: {
    title: "Die Dateien konnten nicht geladen werden",
    detail: "Prüfe die Verbindung und versuche es noch einmal.",
    saves: "Die früheren Versionen konnten nicht geladen werden.",
    paperwork: "Absender, Datum und Betrag konnten nicht geladen werden.",
  },
  refused: {
    noFolder: "Öffne einen Ordner, um etwas hochzuladen.",
    viewOnly: (folder) => `Du kannst „${folder}“ nur ansehen.`,
    external: (name) =>
      `„${name}“ liegt auf einer Festplatte des Servers und lässt sich hier nicht ändern.`,
    externalItems: (one) =>
      `${one ? "Dieses Element liegt auf einer Festplatte des Servers und lässt" : "Diese Elemente liegen auf einer Festplatte des Servers und lassen"} sich hier nicht ändern.`,
    searching: "Schließe die Suche, um einem Ordner Dateien hinzuzufügen.",
    already: "Diese Elemente sind schon in diesem Ordner.",
    intoItself: (move) =>
      `Ein Ordner lässt sich nicht in sich selbst ${move ? "verschieben" : "kopieren"}.`,
    noLonger: "Die ausgewählten Elemente sind nicht mehr in diesem Ordner.",
  },
  added: {
    copy: (name) => `Als eigene Kopie gespeichert: „${name}“.`,
    notCreated: (names) => `Nicht erstellt: ${names}.`,
    notRead: (names) => `Nicht lesbar: ${names}.`,
    noneRead: "Die Dateien konnten nicht gelesen werden.",
  },
  created: {
    hidden: (name) =>
      `„${name}“ ist erstellt. Versteckte Elemente werden hier nicht angezeigt.`,
    notListed: (name) =>
      `„${name}“ ist erstellt, aber die Liste konnte nicht aktualisiert werden.`,
    further: (name) =>
      `„${name}“ ist erstellt und steht weiter unten in der Liste.`,
  },
  renamed: {
    hidden: (name) =>
      `„${name}“ ist jetzt versteckt. Versteckte Elemente werden hier nicht angezeigt.`,
    further: (name) => `„${name}“ steht jetzt weiter unten in der Liste.`,
  },
  trashed: (name, count) => `${what(name, count)} ${is(count)} im Papierkorb.`,
  notTrashed: (count) =>
    `${items(count)} ${could(count)} nicht in den Papierkorb verschoben werden.`,
  moved: (name, count, folder) =>
    `${what(name, count)} ${was(count)} ${to(folder)} verschoben.`,
  copied: (name, count, folder) =>
    `${what(name, count)} ${was(count)} ${to(folder)} kopiert.`,
  cut: (name, count) =>
    `${what(name, count)} ${is(count)} ausgeschnitten. Öffne einen Ordner und füge ${count === 1 ? "das Element" : "die Elemente"} dort ein.`,
  copy: (name, count) =>
    `${what(name, count)} ${is(count)} kopiert. Öffne einen Ordner und füge die Kopie dort ein.`,
  note: {
    discardFirst: "Verwirf diesen Entwurf, bevor du eine neue Notiz anfängst.",
    badName: "Ungültiger Name",
    badNameAbout: "Ein Name darf weder / noch \\ enthalten.",
  },
};
