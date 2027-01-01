/** The texts of adding photos by upload. The notes about single files are in `upload-notes.ts`. */
import type { NOTES } from "../upload-notes.ts";
import { photosTexts } from "./index.ts";

export const uploadEn = {
  sharedHome:
    "Other people can see your home space, so they will see these uploads.",
  anyway: "Upload anyway",
  cancel: "Cancel uploads",
  held: "Waiting for your answer",
  adding: "Adding to the album",
  uploading: (count: number): string =>
    `Uploading ${String(count)} ${count === 1 ? "photo" : "photos"}`,
  notes: undefined as Record<keyof typeof NOTES, string> | undefined,
};

export type UploadTexts = typeof uploadEn;

/** These texts for the window a component is in; call it while the component is set up. */
export const uploadTexts = (): UploadTexts => photosTexts().upload ?? uploadEn;
