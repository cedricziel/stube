import type { PhotosTexts } from "./index.ts";

/** German with "du", in the words of the phone app. */
const things = (kind: "all" | "photo" | "video"): string => (kind === "video" ? "Videos" : "Fotos");

export const de: PhotosTexts = {
  nav: { sections: "Bereiche in Fotos", timeline: "Mediathek", albums: "Alben" },
  sidebar: {
    favourites: "Favoriten",
    archive: "Archiv",
    newAlbum: "Neues Album",
    allAlbums: "Alle Alben",
    sharedWithMe: "Mit mir geteilt",
    albumsFailed: "Die Alben konnten nicht geladen werden.",
  },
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
