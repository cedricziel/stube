import { albumsDe } from "./albums-de.ts";
import type { PhotosTexts } from "./index.ts";

/** German with "du", in the words of the phone app. */
const things = (kind: "all" | "photo" | "video"): string => (kind === "video" ? "Videos" : "Fotos");

const photos = (count: number): string => (count === 1 ? "Foto" : "Fotos");
const items = (count: number): string => (count === 1 ? "Objekt" : "Objekte");

export const de: PhotosTexts = {
  locale: "de",
  nav: { sections: "Bereiche in Fotos", timeline: "Mediathek", albums: "Alben" },
  sidebar: {
    favourites: "Favoriten",
    archive: "Archiv",
    newAlbum: "Neues Album",
    allAlbums: "Alle Alben",
    sharedWithMe: "Mit mir geteilt",
    albumsFailed: "Die Alben konnten nicht geladen werden.",
  },
  albumActions: {
    add: "Fotos hinzufügen",
    edit: "Album bearbeiten",
    share: "Album teilen",
    download: "Album herunterladen",
    leave: "Album verlassen",
  },
  albumMenu: { open: "Öffnen", actionsFor: (title) => `Aktionen für „${title}“` },
  albums: albumsDe,
  news: { spoken: "neu", album: "Neu", count: (count) => `${count} neu` },
  lazy: {
    loading: "Wird geladen",
    failed: "Dieser Teil konnte nicht geladen werden. Lade die Seite neu und versuche es noch einmal.",
    uploadsFailed:
      "Dieser Teil konnte nicht geladen werden, und deine Dateien sind noch nicht hochgeladen. Lade die Seite neu und füge sie dann noch einmal hinzu.",
    reload: "Neu laden",
    backToAlbums: "Zurück zu den Alben",
  },
  more: { retry: "Noch einmal versuchen", loading: "Weitere Fotos werden geladen" },
  timeline: {
    photos: "Fotos",
    skip: "Zu den Fotos springen",
    kinds: { all: "Alle", photo: "Fotos", video: "Videos" },
    mediaType: "Art",
    show: "Anzeigen",
    upload: "Hochladen",
    select: "Auswählen",
    loading: "Mediathek wird geladen",
    grid: "Fotos nach Datum",
    jumpToMonth: "Zu einem Monat",
    month: (month, count) => `${month} (${String(count)} ${items(count)})`,
    loadingMonth: (month) => `${month} wird geladen`,
    emptyMonth: "Keine Fotos in diesem Monat.",
    loadFailed: "Die Mediathek konnte nicht geladen werden",
    monthFailed: "Der Monat konnte nicht geladen werden",
    monthsUnread: "Einige Monate konnten nicht geladen werden; nichts wurde ausgewählt",
    importExported: "Exportierte Mediathek importieren",
    importFailed: "Der Import konnte nicht geöffnet werden. Versuche es noch einmal.",
  },
  selection: {
    toolbar: "Auswahl",
    leave: "Auswahl beenden",
    count: (count) => `${String(count)} ausgewählt`,
    cap: (cap) => `Es lassen sich höchstens ${String(cap)} Fotos auf einmal auswählen.`,
    addCap: (cap) => `Wähle höchstens ${String(cap)} Fotos auf einmal aus`,
    more: "Mehr",
    month: (month) => `${month} auswählen`,
    select: "Auswählen",
    open: "Öffnen",
    addToAlbum: "Zu Album hinzufügen",
    actions: {
      Favourite: "Zu Favoriten",
      Unfavourite: "Aus Favoriten entfernen",
      Archive: "Archivieren",
      Unarchive: "Aus dem Archiv holen",
    },
    photoActions: "Aktionen für das Foto",
    actionsFor: (count) => `Aktionen für ${String(count)} ${photos(count)}`,
    done: (flag, value, updated) => {
      const what = `${String(updated)} ${photos(updated)}`;
      if (flag === "favourite") return value ? `${what} als Favorit markiert` : `${what} aus den Favoriten entfernt`;
      return value ? `${what} archiviert` : `${what} aus dem Archiv geholt`;
    },
    missing: (count) => `${String(count)} ${count === 1 ? "ist" : "sind"} nicht mehr verfügbar`,
    failed: (flag, value) => {
      const failed = "Die Fotos konnten nicht";
      if (flag === "favourite")
        return value ? `${failed} als Favorit markiert werden` : `${failed} aus den Favoriten entfernt werden`;
      return value ? `${failed} archiviert werden` : `${failed} aus dem Archiv geholt werden`;
    },
  },
  download: {
    label: "Herunterladen",
    nothing: "Es gibt nichts herunterzuladen.",
    starting: (coming) => `Wird heruntergeladen: ${coming}.`,
    notStarted: "Nicht gestartet? Versuche es noch einmal",
    tryAgain: "Noch einmal versuchen",
    gone: "Das ist nicht mehr verfügbar.",
    failed: "Das Herunterladen konnte nicht starten.",
    withoutClip: "Ohne den Bewegungsclip heruntergeladen, weil er nicht verfügbar ist.",
    close: "Meldung schließen",
    coming: (count, number, size) => `${number} ${items(count)}, etwa ${size}`,
  },
  asset: {
    from: (video, time) => `${video ? "Video" : "Foto"} vom ${time}`,
    fileFrom: (video, time) => `${video ? "Video" : "Foto"}, Datei vom ${time}`,
    favourite: "Favorit",
    previewUnavailable: "Keine Vorschau",
    previewUnavailableNamed: "keine Vorschau",
    previewPending: "Vorschau noch nicht fertig",
    fresh: "neu",
    mark: "Neu",
  },
  empty: {
    timeline: (kind) => ({
      title: `Noch keine ${things(kind)}`,
      description: `Hier erscheinen die ${things(kind)} aus der Mediathek des Haushalts.`,
    }),
    favourites: (kind) => ({
      title: kind === "all" ? "Noch keine Favoriten" : `Keine ${things(kind)} unter den Favoriten`,
      description: `Markiere ein ${kind === "video" ? "Video" : "Foto"} als Favorit, dann erscheint es hier.`,
    }),
    archive: (kind) => ({
      title: kind === "all" ? "Nichts archiviert" : `Keine ${things(kind)} im Archiv`,
      description: `Hier erscheinen archivierte ${things(kind)}.`,
    }),
  },
};
