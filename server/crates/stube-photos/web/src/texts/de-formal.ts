import { linksDeFormal } from "./links-de.ts";
import { mountedDe } from "./mounted-de.ts";
import { albumPhotosDeFormal } from "./album-photos-de.ts";
import { addAlbumDeFormal } from "./add-de.ts";
import { phonesDeFormal } from "./phones-de.ts";
import { uploadDeFormal } from "./upload-de.ts";
import { importDeFormal } from "./import-de.ts";
import { albumPageDeFormal } from "./album-de.ts";
import { mapDeFormal } from "./map-de.ts";
import { peopleDeFormal } from "./people-de.ts";
import { albumsDeFormal } from "./albums-de.ts";
import { de } from "./de.ts";
import type { PhotosTexts } from "./index.ts";

/** German with "Sie": only the texts that address the person differ. */
export const deFormal: PhotosTexts = {
  ...de,
  albums: albumsDeFormal,
  people: peopleDeFormal,
  map: mapDeFormal,
  albumPhotos: albumPhotosDeFormal,
  phones: phonesDeFormal,
  imports: importDeFormal,
  upload: uploadDeFormal,
  mounted: mountedDe,
  links: linksDeFormal,
  addAlbum: addAlbumDeFormal,
  albumPage: albumPageDeFormal,
  add: {
    ...de.add,
    notAllowed: "Zu diesem Album können Sie nichts hinzufügen.",
  },
  lazy: {
    ...de.lazy,
    failed:
      "Dieser Teil konnte nicht geladen werden. Laden Sie die Seite neu und versuchen Sie es noch einmal.",
    uploadsFailed:
      "Dieser Teil konnte nicht geladen werden, und Ihre Dateien sind noch nicht hochgeladen. Laden Sie die Seite neu und fügen Sie sie dann noch einmal hinzu.",
  },
  timeline: {
    ...de.timeline,
    importFailed:
      "Der Import konnte nicht geöffnet werden. Versuchen Sie es noch einmal.",
  },
  selection: {
    ...de.selection,
    addCap: (cap) => `Wählen Sie höchstens ${String(cap)} Fotos auf einmal aus`,
  },
  download: {
    ...de.download,
    notStarted: "Nicht gestartet? Versuchen Sie es noch einmal",
  },
  viewer: {
    ...de.viewer,
    originalFailed:
      "Das Original lässt sich nicht anzeigen; Sie sehen die Vorschau",
  },
  empty: {
    ...de.empty,
    person: {
      ...de.empty.person,
      description: "Zurzeit sehen Sie kein Foto von ihr.",
    },
    area: {
      ...de.empty.area,
      description: "Keines der Fotos, die Sie sehen, wurde hier aufgenommen.",
    },
    favourites: (kind) => ({
      ...de.empty.favourites(kind),
      description: `Markieren Sie ein ${kind === "video" ? "Video" : "Foto"} als Favorit, dann erscheint es hier.`,
    }),
  },
};
