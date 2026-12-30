import { de } from "./de.ts";
import type { PhotosTexts } from "./index.ts";

/** German with "Sie": only the texts that address the person differ. */
export const deFormal: PhotosTexts = {
  ...de,
  lazy: {
    ...de.lazy,
    failed: "Dieser Teil konnte nicht geladen werden. Laden Sie die Seite neu und versuchen Sie es noch einmal.",
    uploadsFailed:
      "Dieser Teil konnte nicht geladen werden, und Ihre Dateien sind noch nicht hochgeladen. Laden Sie die Seite neu und fügen Sie sie dann noch einmal hinzu.",
  },
  empty: {
    ...de.empty,
    favourites: (kind) => ({
      ...de.empty.favourites(kind),
      description: `Markieren Sie ein ${kind === "video" ? "Video" : "Foto"} als Favorit, dann erscheint es hier.`,
    }),
  },
};
