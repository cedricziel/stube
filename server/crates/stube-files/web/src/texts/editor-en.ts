/** Where a separate file goes: a folder, or null for Notes in the person's Home. */
type Place = string | null;
const at = (place: Place): string => place ?? "Notes in your Home";

/** The dialog that edits one note in Files, and the locked copy it keeps on the device, in English. */
export const editor = {
  title: "Edit offline note",
  map: "Map or photo",
  file: "Markdown file",
  close: "Close",
  refused: {
    tooLong: "This note exceeds 1 MiB.",
    notNote: "Choose a .md or .markdown file up to 1 MiB.",
    notText: "Could not read the file as UTF-8 Markdown.",
    notPicture: "Choose a PNG, JPEG, GIF, WebP or AVIF image up to 16 MiB.",
    empty: "An empty note is not saved. The note keeps its earlier text.",
    /** The version of the note is not known, so it cannot be replaced. */
    alone: "This text can only be saved as a separate file.",
  },
  /** What saving does, said above the buttons. */
  about: {
    updates: (name: string) =>
      `Save note updates ${name}. Closing the editor or leaving does the same. If someone else changed it meanwhile, nothing is overwritten and your text is saved as a separate file. Save a copy leaves ${name} unchanged.`,
    creates: (place: Place) =>
      `The note is saved in ${at(place)} when you choose Create note. If the name is taken, both files are kept.`,
    uploads: (place: Place) =>
      `Only the note will upload to ${at(place)} as a separate copy.`,
    /** How long the text lasts: as long as the window of Files, or only this note. */
    lasts: (window: boolean) =>
      `Unsaved edits last until you ${window ? "close this Files window" : "leave this note"}.`,
  },
  save: "Save note",
  copy: "Save a copy",
  /** Beside a note in a folder the person may not add to. */
  copyHome: "Save a copy in Notes",
  create: "Create note",
  upload: "Upload copy",
  created: (name: string, folder: string) =>
    `${name} was created in ${folder}.`,
  createdUpdates: (name: string, folder: string) =>
    `${name} was created in ${folder}. Save note now updates it.`,
  createdEarlier: (name: string, folder: string) =>
    `The first version of ${name} is already in ${folder}. Create note saves your changes as a separate copy.`,
  queued: (created: boolean) =>
    `${created ? "Note" : "Copy"} queued. Check Uploads for progress or retry.`,
  discard: {
    draft: "Discard draft",
    /** `folder`: the note has files in a folder, and not only on the device. */
    sure: (folder: boolean) =>
      `Discard this draft? ${folder ? "Files already in the folder stay unchanged." : "Your local file stays unchanged."}`,
    keep: "Keep editing",
    yes: "Discard",
  },
  /** The copy on this device that a passphrase locks. */
  device: {
    offline: "Reconnect to enable device copies.",
    again: "Retry device storage",
    unavailable: "Device storage unavailable.",
    changed: "Device copy changed. Close and reopen the editor.",
    notUnlocked:
      "Could not unlock this draft. Check your passphrase and folder.",
    notReplaced:
      "Replacement failed. Your previous copy and passphrase are unchanged.",
    failed:
      "Could not change the device copy. Check storage and reopen the editor.",
    removeSure: "Remove the locked copy for this folder from this device?",
    removeYes: "Confirm removal",
    remove: "Remove locked copy",
    removed: "Locked copy removed.",
    cancel: "Cancel",
    other:
      "This folder has a locked copy. Editing or discarding this draft leaves that copy unchanged.",
    update: "Update locked copy",
    passphrase: "Draft passphrase",
    unlockAbout: "Unlock the copy for this folder.",
    lockAbout:
      "Use a long, unique passphrase. It cannot be reset. Only the current note is saved, without the map.",
    replace: "Confirm replacement",
    unlock: "Unlock draft",
    lock: "Lock draft",
    keep: "Keep on device",
    working: "Working on device copy…",
    saved: "Locked copy saved on this device.",
    later: "Later edits are unsaved.",
  },
};

export type EditorTexts = typeof editor;
