import type { ProblemError } from "@stube/sdk";
import { upload } from "./upload-en.ts";
import { write } from "./write-en.ts";

const notes = (count: number): string =>
  count === 1 ? "1 note" : `${String(count)} notes`;

const PART = "because you cannot open the whole notebook.";

/** The page of one note, saving it and ticking its checkboxes, in English. */
export const note = {
  write,
  upload,
  new: "New note",
  note: "Note",
  back: "Back to the notes",
  opening: "Opening note",
  empty: "This note is empty",
  status: {
    offline: "Not saved: no connection",
    failed: "Not saved",
    saving: "Saving…",
    notYet: "Not saved yet",
    saved: "Saved",
    /** The browser refuses to store it. */
    unkept:
      "This browser does not keep unsaved text. Leave this page open until the note is saved.",
  },
  noConnection: "There is no connection.",
  /** Links in a note that open nothing. */
  links: {
    outsideBook: "This link leads out of the notebook, so it does not open.",
    outsideFolder: "This link leads out of the folder, so it does not open.",
    noFile: (name: string) => `There is no file called ${name} here.`,
    /** The same for a note that is missing and for one the person may not see. */
    noNote: (name: string) => `There is no note called ${name} here.`,
  },
  noEditor: "The editor could not be loaded. Reload the page to write.",
  page: {
    tooLong: "This note is too long to show here",
    notText: "This note can't be shown as text",
    unchanged: "It is unchanged. You can open or download it in Files.",
    openInFiles: "Open in Files",
    textOf: (title: string) => `Text of ${title}`,
    textOfNew: "Text of the new note",
    firstLine: "The first line is the name",
    write: "Write, or type / for more",
  },
  menu: {
    more: "More",
    picture: "Add a picture",
    rename: "Rename",
    nameFile: (name: string) => `Name the file “${name}”`,
    move: "Move",
    versions: "Versions",
    finished: "Show finished text",
    markdown: "Show Markdown",
    delete: "Delete",
  },
  pictures: {
    others: (names: string) =>
      `${names}: this kind of file can't be shown in a note. Add it in Files.`,
    /** Some would be lost by what the person is about to do. */
    waiting: {
      move: "Some pictures are not in this note yet. Wait for them or remove them, then move the note.",
      delete:
        "Some pictures are not in this note yet. Wait for them or remove them, then delete the note.",
    },
  },
  /** The person may no longer open the notebook. */
  lost: {
    unsaved: "You can no longer open this notebook. Your text is not saved.",
    title: "You can no longer open this notebook",
    about: "Someone may have stopped sharing it, or it was removed.",
  },
  action: {
    save: "Save note",
    copy: "Save a copy in my Home",
    discard: "Discard my changes",
  },
  leave: {
    title: "Leave without saving?",
    saving: (name: string) => `${name} is still being saved.`,
    stay: "Keep editing",
    go: "Leave without saving",
  },
  /** What became of the text. */
  save: {
    refused: (why: string) =>
      `${why} Nothing was saved. Your text is still here.`,
    undoConflict: "Someone else changed this note, so their text stays.",
    undoRefused: (why: string) => `Your undo was not saved. ${why}`,
    reopen: (failure: string) => `${failure} New note opens it again.`,
    changedNoPlace: (title: string) =>
      `Someone else changed ${title} meanwhile, and you can't add notes to this folder. Your text is still here.`,
    noNotebook:
      "You can't add notes to this notebook any more. Your text is still here.",
    noFolder: "You can't add files to this folder. Your text is still here.",
    both: (title: string, other: string) =>
      `Someone else changed ${title} meanwhile. Their text is kept, and yours is in ${other}.`,
    joined: (title: string) =>
      `Changes somebody else made in ${title} were added.`,
    ownNotes: (title: string) => `Your text is in ${title}, in your own Notes.`,
    /** Text that an earlier page left on the device. */
    resumed: (title: string) => `Your unsaved text in ${title} is saved now.`,
    saved: (name: string, moved: boolean) =>
      `Saved ${name}.${moved ? " It was renamed or moved since you opened it." : ""}`,
    /** `home`: in the folder Notes in the person's Home. `updates`: the next save goes there. */
    copied: (name: string, home: boolean, updates: boolean) =>
      `Your text is saved as ${name}${home ? " in Notes in your Home" : ""}.${updates ? " Save note now updates it." : ""}`,
    changedAlone: (name: string) =>
      `Someone else changed ${name} since you opened it, so nothing was overwritten. Your text is still here. You can't add files to its folder, so save a copy in your own Notes folder.`,
    changedCopied: (name: string, copy: string, updates: boolean) =>
      `Someone else changed ${name} since you opened it, so nothing was overwritten. Your text is saved as ${copy}.${updates ? ` Save note now updates ${copy}.` : ""}`,
    unsure:
      "Stube didn't confirm the save. Your text is still here. Choose Save note to try again.",
    unsureWhy: "Stube didn't confirm it.",
    /** A new note whose first save got no answer, too long ago to send it again. */
    maybe: (title: string) =>
      `Your text may already be in ${title}, but Stube never confirmed it. It is still here, in the list of notes.`,
    gone: "You can no longer open this note.",
    viewOnly: "You can view this note but not change it.",
    full: (problem: ProblemError): string =>
      problem.extensions["scope"] === undefined
        ? "There isn't enough storage space."
        : upload.noSpace(problem),
    /** The server's own words for anything else. */
    other: (title: string) => `${title}.`,
  },
  /** Unsaved text on this device whose note the person cannot open any more. */
  rescue: {
    line: (title: string) =>
      `You can't open the note ${title} any more. Your unsaved text is still here.`,
    show: "Show my text",
    title: "Your unsaved text",
    about: (title: string) =>
      `You can't open the note ${title} any more. This text is only on this device.`,
    maybeLine: (title: string) =>
      `Stube never confirmed your new note ${title}. Your text is still here.`,
    maybeAbout: (title: string) =>
      `Your text may already be in ${title}, but Stube never confirmed it. Look for that note before you save the text again.`,
    text: "Your text",
    notebook: "Notebook for the new note",
    later: "Later",
    remove: "Delete from this device",
    copy: "Copy text",
    save: "Save as a new note",
    copied: "Your text is copied. It also stays on this device.",
    notCopied:
      "The text could not be copied. Select it here and copy it yourself.",
    noNotes: "You can't add notes to this notebook. Choose another one.",
    unsure: "Stube didn't confirm it. Your text is still here. Try again.",
    sure: "Delete this text from this device? Stube has no other copy of it.",
    maybeSure:
      "Delete this text from this device? Stube may have no other copy of it.",
    cancel: "Cancel",
    delete: "Delete",
  },
  notDeleted: (title: string) => `${title} was not deleted. Try again.`,
  ticks: {
    keepsChanging: (name: string) => `${name} keeps changing.`,
    unread: (name: string) =>
      `${name} changed meanwhile and could not be read again.`,
    notNote: (name: string) =>
      `${name} changed meanwhile and can't be shown as a note any more.`,
    gone: (name: string, count: number) =>
      `${name} was changed meanwhile, so ${count === 1 ? "one tick was not saved." : `${String(count)} ticks were not saved.`} This is the note as it is now.`,
    back: (why: string, count: number) =>
      `${why} ${count === 1 ? "Your tick was" : "Your ticks were"} not saved.`,
  },
  view: {
    missing: "No note with this name yet",
    done: "Done",
    notDone: "Not done",
  },
  linked: { title: "Linked from", more: "And more notes." },
  rename: {
    title: "Rename note",
    action: "Rename",
    alone: "Rename only the note",
    tooMany: (count: number) =>
      `${notes(count)} link here, too many to change. Links to the old name in ${notes(count)} will stop working.`,
    unchecked: `Links to this note will not change, ${PART}`,
    /** `shared`: other people have the notebook too. */
    will: (count: number, shared: boolean) =>
      `${notes(count)} ${count === 1 ? "links" : "link"} here and will get the new name${shared ? ", also those of other people" : ""}.`,
    keeps: (count: number) =>
      `${notes(count)} ${count === 1 ? "keeps" : "keep"} the old name in ${count === 1 ? "its" : "their"} links.`,
    done: (name: string) => `Renamed to ${name}.`,
    doneAlone: (name: string, count: number) =>
      `Renamed to ${name}. Links to the old name in ${notes(count)} no longer work.`,
    now: (count: number) =>
      `${notes(count)} now ${count === 1 ? "links" : "link"} to the new name.`,
    uncheckedNow: `Links to this note did not change, ${PART}`,
  },
};

export type NoteTexts = typeof note;
