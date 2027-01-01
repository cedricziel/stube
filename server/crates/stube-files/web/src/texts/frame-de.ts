import type { Activity } from "../api.ts";
import type { FrameTexts } from "./frame-en.ts";

const DID: Record<Activity["type"], string> = {
  Create: "erstellt",
  Update: "geändert",
  Move: "verschoben",
  Delete: "in den Papierkorb gelegt",
  Add: "wiederhergestellt",
  Remove: "entfernt",
};

const items = (count: number): string =>
  count === 1 ? "1 Objekt" : `${String(count)} Objekte`;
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
    move: "Der Dialog zum Verschieben",
    paperwork: "„Unterlagen hinzufügen“",
    preview: "Die Ordnervorschau",
    bills: "„Private Rechnungen“",
    requests: "„Dateianfragen“",
    export: "Der Ordnerexport",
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
      `${String(count)}${more ? "+" : ""} ${count === 1 && !more ? "Objekt" : "Objekte"}`,
    selected: (count) => `${String(count)} ausgewählt`,
    gathering: (count) =>
      `Alle Objekte werden geladen, bisher ${String(count)}`,
    trashing: (count) =>
      `${String(count)} Objekte werden in den Papierkorb gelegt`,
  },
  actionsFor: (name, count) =>
    `Aktionen für ${name ?? `${String(count)} Objekte`}`,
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
      `${one ? "Dieses Objekt liegt auf einer Festplatte des Servers und lässt" : "Diese Objekte liegen auf einer Festplatte des Servers und lassen"} sich hier nicht ändern.`,
    searching: "Schließe die Suche, um einem Ordner Dateien hinzuzufügen.",
    already: "Liegt schon in diesem Ordner.",
    intoItself: (move) =>
      `Ein Ordner lässt sich nicht in sich selbst ${move ? "verschieben" : "kopieren"}.`,
    noLonger: "Die ausgewählten Objekte sind nicht mehr in diesem Ordner.",
    noAdding: (folder) => `Du darfst zu „${folder}“ keine Dateien hinzufügen.`,
    noAddingNow: (folder) =>
      `Du darfst zu „${folder}“ keine Dateien mehr hinzufügen.`,
    gone: (folder) => `„${folder}“ gibt es nicht mehr.`,
    noAccess: (folder) => `Du hast keinen Zugriff mehr auf „${folder}“.`,
    unchecked: (folder) =>
      `„${folder}“ konnte nicht geprüft werden. Versuche es noch einmal.`,
  },
  failed: (name, count, how, why) =>
    `${what(name, count)} ${could(count)} nicht ${how === "moved" ? "verschoben" : "kopiert"} werden. ${why === undefined ? "Die Verbindung ist abgebrochen." : `Der Server meldet: „${why}“`}`,
  move: {
    title: "Verschieben",
    from: (name, count, folder) => `${what(name, count)} aus „${folder}“`,
    choose: "Wähle einen Ordner als Ziel.",
    notItem: (name) => `Du darfst „${name}“ nicht verschieben.`,
    notInto: (folder) => `Du darfst zu „${folder}“ nichts hinzufügen.`,
    here: "Hierher verschieben",
  },
  details: {
    close: "Details schließen",
    kind: "Art",
    type: "Dateityp",
    scan: "Scan",
    status: "Status",
    unavailable: "Nicht verfügbar",
  },
  activity: {
    title: "Letzte Aktivitäten",
    said: (who, did, item) =>
      `${who ?? "Jemand"} hat ${item === undefined ? "das" : item === null ? "ein Objekt" : `„${item}“`} ${DID[did]}`,
  },
  link: {
    title: "Link",
    about: (folder) =>
      `Öffnet ${folder ? "diesen Ordner" : "diese Datei"} für Personen, die angemeldet sind und ${folder ? "ihn" : "sie"} schon sehen können. Beim Kopieren wird nichts geteilt, und niemand bekommt dadurch Zugriff.`,
    copy: "Link kopieren",
    copied: "Link kopiert.",
    notCopied:
      "Der Link konnte nicht kopiert werden. Markiere ihn und kopiere ihn selbst.",
    to: (name) => `Link zu „${name}“`,
  },
  download: {
    // Short: it stands beside the name of the folder, also on a small phone.
    folder: "Herunterladen",
    failed: (name) => `„${name}“ konnte nicht heruntergeladen werden.`,
    signedOut:
      "Du bist abgemeldet. Melde dich wieder an, um den Ordner herunterzuladen.",
    gone: "Der Ordner wurde entfernt, oder du hast keinen Zugriff mehr darauf.",
    busy: "Das waren zu viele Anfragen auf einmal. Versuche es gleich noch einmal.",
    other: (why) => `Der Server meldet: „${why}“`,
    started: "Dein Browser kümmert sich um den Download.",
    startedFolder:
      "Dein Browser kümmert sich um den Download. Der Ordner kommt als ZIP.",
    saved: "ZIP gespeichert.",
    notFromLink: "Lässt sich über diesen Link nicht herunterladen",
  },
  sharing: {
    loading: "Wird geladen: wer Zugriff hat",
    household: {
      1: "Alle im Haushalt außer Gästen",
      2: "Alle im Haushalt (auch Gäste)",
    },
    someone: "Jemand",
    with: (names) => `Geteilt mit: ${new Intl.ListFormat("de").format(names)}`,
    link: "Alle mit dem Link",
    space: {
      1: "Alle im Haushalt außer Gästen können sehen, was hier liegt",
      2: "Alle im Haushalt, auch Gäste, können sehen, was hier liegt",
    },
    folder: (who, others, also) => {
      const name =
        who === 1
          ? "allen im Haushalt außer Gästen"
          : who === 2
            ? "allen im Haushalt, auch Gästen,"
            : who;
      const more =
        others === 0
          ? ""
          : ` und ${others === 1 ? "einer weiteren Person" : `${String(others)} weiteren Personen`}`;
      return `${also ? "Außerdem" : "Alles hier ist"} mit ${name}${more} geteilt`;
    },
    linked: (also) =>
      also
        ? "Wer den Link hat, kann es sehen"
        : "Wer den Link hat, kann sehen, was hier liegt",
  },
  added: {
    copy: (name) => `Als eigene Kopie gespeichert: „${name}“.`,
    notCreated: (names) => `Nicht erstellt: ${names}.`,
    notRead: (names) => `Nicht lesbar: ${names}.`,
    noneRead: "Die Dateien konnten nicht gelesen werden.",
  },
  created: {
    hidden: (name) =>
      `„${name}“ ist erstellt. Versteckte Objekte werden hier nicht angezeigt.`,
    notListed: (name) =>
      `„${name}“ ist erstellt, aber die Liste konnte nicht aktualisiert werden.`,
    further: (name) =>
      `„${name}“ ist erstellt und steht weiter unten in der Liste.`,
  },
  renamed: {
    hidden: (name) =>
      `„${name}“ ist jetzt versteckt. Versteckte Objekte werden hier nicht angezeigt.`,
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
    `${what(name, count)} ${is(count)} ausgeschnitten. Öffne einen Ordner und füge ${count === 1 ? "das Objekt" : "die Objekte"} dort ein.`,
  copy: (name, count) =>
    `${what(name, count)} ${is(count)} kopiert. Öffne einen Ordner und füge die Kopie dort ein.`,
  scans: {
    title: "Scans lesen",
    about:
      "Ist das eingeschaltet, findet die Suche auch gescannte PDF-Dateien über die deutschen oder englischen Wörter darauf. Wenn du das ausschaltest, werden die schon gelesenen Wörter gelöscht. Deine Dateien bleiben, wie sie sind. Das gilt für alle im Haushalt.",
    loading: "Einstellung wird geladen",
    on: "Das Lesen ist eingeschaltet. Scans werden im Hintergrund gelesen.",
    off: "Das Lesen ist ausgeschaltet. Die schon gelesenen Wörter werden gelöscht.",
    notSaved: (why) =>
      why === null
        ? "Nicht gespeichert. Prüfe die Verbindung und versuche es noch einmal."
        : `Nicht gespeichert. Der Server meldet: „${why}“`,
  },
  note: {
    discardFirst: "Verwirf diesen Entwurf, bevor du eine neue Notiz anfängst.",
  },
};
