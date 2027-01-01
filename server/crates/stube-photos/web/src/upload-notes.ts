/**
 * What the upload queue says about a file, in English. The queue keeps these sentences, and the
 * screen says them in its own language. What the server said stays as it arrived.
 */
import type { UploadTexts } from "./texts/upload-en.ts";

export const NOTES = {
  unsupported: "Not a photo or video that Photos can show",
  empty: "This file is empty",
  unknown: "Could not check where to upload. Try again.",
  switched:
    "You switched to another account or household. Reload this page, then choose the files again.",
  noHome: "You have no home space to upload to",
  noFolder: "No private folder could be made for your uploads",
  known: "Already in your library",
  cancelledSaved: "In your library, not in the album",
  lost: "The connection was lost",
  tooLarge: "Too large",
  late: "Uploaded, not yet in the album",
  forbidden: "Uploaded, but you can’t add to this album",
  notAdded: "Uploaded, but it could not be added to the album",
  // As `noSpaceMessage` of `@stube/upload` words them.
  fullAccount:
    "Your storage is full. Delete files for good or ask a household admin for more space.",
  fullHousehold:
    "This household's storage is full. Ask a household admin for more space.",
  fullInstance: "The server is out of space. Ask whoever runs it to make room.",
  full: "There is no space left for this upload. Ask a household admin.",
} as const;

export function sayUpload(note: string, texts: UploadTexts): string {
  const key = (Object.keys(NOTES) as (keyof typeof NOTES)[]).find(
    (name) => NOTES[name] === note,
  );
  return key && texts.notes ? texts.notes[key] : note;
}
