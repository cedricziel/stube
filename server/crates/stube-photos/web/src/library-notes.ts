/**
 * What an import says about single files, its stops and its receipt. The import keeps these English
 * sentences; `sayNote` puts them into the window's language where they are shown or saved.
 */
import type { ImportTexts } from "./texts/import-en.ts";

export const NOTES = {
  unsafePath: "Unsafe path",
  encrypted: "Encrypted",
  irregular: "Not a regular file",
  bomb: "Unpacks to far more than its size",
  unfinished: "This download is not finished",
  onlyZip: "Stube reads only ZIP files",
  badZip: "This ZIP could not be read",
  noDetails: "No details found in the export",
  broken: "Its details could not be read",
  unread: "This file could not be read",
  unsure:
    "The export cut its name off, so the details may belong to another picture. They are not added",
  noPicture:
    "No picture certainly fits these details. Its part may be missing, or the export cut its name off.",
  inTrash: "In the trash of the export",
  macFile: "Made by a Mac for its own use",
  notMedia: "Not a picture or video",
  unknownType: "Stube does not know this type",
  describesNothing: "Describes no picture",
  trashedName:
    "Left out as in the trash of the export. Its name is cut off, so another picture may be meant.",
  onlyFiles: "Photos cannot show this type. It is kept in Files.",
  noDate: "The export has no date for it",
  videoPlace:
    "Photos does not show a video’s place or caption from the export yet. They are kept beside it.",
  switched:
    "You switched to another account or household. Reload this page, then choose the export again.",
  shared:
    "Other people can see your home space or the import folder, so nothing more was imported. Stop sharing it in Files, then try again.",
  signedOut:
    "Your session ended. Reload this page, sign in, then choose the same export again.",
  late: "Imported, but not in Photos yet",
  otherXmp:
    "Another XMP file is beside it in Stube, so the details from the export are not added",
  gone: "Its file was not found in Stube, so the details from the export are not added",
  clip: "Photos shows this video as part of a Live Photo, so its details from the export are not added",
  changed:
    "Its file in Stube has changed since, so the details are not added. Choose the export again.",
  seen: "Other people can see it in Stube, so the details from the export are not added",
  unanswered:
    "Stube could not say where it is, so the details from the export are not added",
  ownDate:
    "Photos keeps the date it has for this picture, which is not the one in the export. The export’s date is kept beside it.",
  videoDate:
    "Photos shows another date for this video than the export. The export’s details are kept beside it.",
  tooMany: "This selection has too many files. Choose fewer parts at a time.",
  lost: "The connection was lost",
  full: "Your Stube storage is full. Free up space, then continue.",
  fullHousehold:
    "This household's storage is full. Ask a household admin for more space.",
  fullInstance: "The server is out of space. Ask whoever runs it to make room.",
  tooLarge: "Too large for this Stube server",
  nothing: "There are no photos or videos in this selection.",
  empty: "This file is empty",
  changedWhileRead:
    "This file changed while it was read. Choose the export again.",
  progress: "Importing a library",
  imported: "Imported",
  known: "Already in Stube",
  detailed: "Details added",
  copy: "Same as another item",
  files: "Kept in Files",
  waiting: "Not imported yet",
  failed: "Not imported",
  details: "Details",
  leftOut: "Left out",
  refused: "Refused",
} as const;

export type NoteKey = keyof typeof NOTES;

const keys = new Map<string, NoteKey>(
  (Object.keys(NOTES) as NoteKey[]).map((key) => [NOTES[key], key]),
);

/** The notes that carry a name or a number. */
const TRASHED_WITH = /^Left out because (.*) is in the trash of the export$/s;
const NOT_ADDED = /^(\d+) could not be added$/;
const NOT_THERE = /^(\d+) of its items are not in Photos yet$/;

/** A note in this language; what the server said, and everything in English, stays as it is. */
export function sayNote(note: string, texts: ImportTexts): string {
  const words = texts.notes;
  if (!words) return note;
  const key = keys.get(note);
  if (key) return words.fixed[key];
  const name = TRASHED_WITH.exec(note)?.[1];
  if (name !== undefined) return words.trashedWith(name);
  const refused = NOT_ADDED.exec(note)?.[1];
  if (refused !== undefined) return words.notAdded(Number(refused));
  const absent = NOT_THERE.exec(note)?.[1];
  if (absent !== undefined) return words.notThere(Number(absent));
  return note;
}
