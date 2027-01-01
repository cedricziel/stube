/** The list of albums in German, in the words of the phone app: "du", then where "Sie" differs. */
import type { AlbumsTexts } from "./albums-en.ts";

const items = (count: number): string =>
  `${new Intl.NumberFormat("de").format(count)} ${count === 1 ? "Objekt" : "Objekte"}`;

const nameLimit = "Der Name braucht 1 bis 200 Zeichen.";

export const albumsDe: AlbumsTexts = {
  title: "Alben",
  switch: "Welche Alben",
  mine: "Meine Alben",
  sharedWithMe: "Mit mir geteilt",
  links: "Geteilte Links",
  newAlbum: "Neues Album",
  loading: "Alben werden geladen",
  loadFailed: "Die Alben konnten nicht geladen werden",
  none: "Noch keine Alben",
  noneMeaning: "Hier erscheinen deine eigenen Alben.",
  nothingShared: "Noch nichts mit dir geteilt",
  nothingSharedMeaning:
    "Hier erscheinen Alben, die andere im Haushalt mit dir teilen.",
  countUnavailable: "Anzahl nicht verfügbar",
  countUpdating: "Anzahl wird aktualisiert …",
  more: "Weitere Alben laden",
  allShown: "Alle Alben werden angezeigt",
  moreFailed: "Weitere Alben konnten nicht geladen werden",
  created: "Album erstellt",
  items,
  shared: (held) => `${held} · Geteilt`,
  sharedBy: (name, held) => `Geteilt von ${name} · ${held}`,
  leftBehind: {
    entry: (count) => `Zurückgelassene Alben (${String(count)})`,
    title: "Zurückgelassene Alben",
    back: "Zurück zu den Alben",
    none: "Keine zurückgelassenen Alben",
    meaning:
      "Die Personen, die diese Alben geteilt haben, sind nicht mehr im Haushalt. Deshalb kann nur die Haushaltsleitung sie löschen.",
    someone: "Jemand, der nicht mehr dabei ist",
    seenBy: (people, everyone) =>
      everyone
        ? "Alle im Haushalt sehen es"
        : people === 1
          ? "1 Person sieht es"
          : `${String(people)} Personen sehen es`,
    delete: "Löschen",
    deleteOf: (title) => `„${title}“ löschen`,
    dialog: "Album löschen",
    question: (title) =>
      `„${title}“ löschen? Danach sieht es niemand mehr. Fotos werden dabei nicht gelöscht.`,
    cancel: "Abbrechen",
    confirm: "Löschen",
    deleted: (title) => `„${title}“ ist gelöscht.`,
    failed: "Das Album konnte nicht gelöscht werden. Versuche es noch einmal.",
    deleteFailed: "Das Album konnte nicht gelöscht werden",
  },
  create: {
    title: "Neues Album",
    name: "Name des Albums",
    description: "Beschreibung",
    cancel: "Abbrechen",
    submit: "Erstellen",
    pending: "Das Album wird noch erstellt. Versuche es gleich noch einmal.",
    notAllowed: "Du kannst keine Alben erstellen",
    failed:
      "Es ist nicht sicher, ob das Album erstellt wurde. Versuche es mit denselben Angaben noch einmal.",
    offline:
      "Das Album konnte nicht erstellt werden. Prüfe deine Verbindung und versuche es noch einmal.",
    gone: "Das Album konnte nicht erstellt werden",
    createFailed: "Das Album konnte nicht erstellt werden",
  },
  draft: {
    titleMissing: nameLimit,
    titleLong: () => nameLimit,
    descriptionLong: (max) => `Höchstens ${String(max)} Zeichen sind möglich.`,
  },
};

export const albumsDeFormal: AlbumsTexts = {
  ...albumsDe,
  noneMeaning: "Hier erscheinen Ihre eigenen Alben.",
  nothingShared: "Noch nichts mit Ihnen geteilt",
  nothingSharedMeaning:
    "Hier erscheinen Alben, die andere im Haushalt mit Ihnen teilen.",
  leftBehind: {
    ...albumsDe.leftBehind,
    failed:
      "Das Album konnte nicht gelöscht werden. Versuchen Sie es noch einmal.",
  },
  create: {
    ...albumsDe.create,
    pending:
      "Das Album wird noch erstellt. Versuchen Sie es gleich noch einmal.",
    notAllowed: "Sie können keine Alben erstellen",
    failed:
      "Es ist nicht sicher, ob das Album erstellt wurde. Versuchen Sie es mit denselben Angaben noch einmal.",
    offline:
      "Das Album konnte nicht erstellt werden. Prüfen Sie Ihre Verbindung und versuchen Sie es noch einmal.",
  },
};
