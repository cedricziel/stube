import type { ProblemError } from "@stube/sdk";
import { toProblem } from "../api.ts";

const notes = (count: number): string =>
  count === 1 ? "1 note" : `${String(count)} notes`;
const links = (count: number): string => `Links in ${notes(count)}`;

/** The window of Notes around the open note, in English. */
export const window = {
  title: "Notes",
  /** Why something failed; anything but a server problem is a lost connection. */
  problem: (error: unknown): ProblemError =>
    toProblem(error, {
      title: "Files could not be loaded",
      detail: "Check your connection and try again.",
    }),
  opening: "Opening Notes",
  openingBook: "Opening notebook",
  cancel: "Cancel",
  close: "Close",
  tryAgain: "Try again",
  undo: "Undo",
  who: {
    alone: "Only you can see this notebook",
    others: "Others can see this notebook too",
    shared: "Shared with you",
  },
  bar: {
    label: "Notebook",
    open: "Open a note",
    openTip: "Open a note by its name or text (Ctrl or Cmd + O)",
    today: "Today",
    todayTip: "The note for today",
    notesIn: (book: string) => `Notes in ${book}`,
  },
  astray: "A text is not saved, and its notebook is gone.",
  showText: "Show the text",
  closed: "You can't open this notebook",
  openBook: (name: string) => `Open ${name}`,
  none: "No notes here yet. Markdown files you put in this folder in Files show here too.",
  gone: "This note is not here",
  goneAbout: "It may have been moved, renamed or deleted.",
  first: "Write your first note",
  choose: "Choose a note",
  start: "Start writing",
  noToday: "There is no note for today yet.",
  hidden:
    "Names that begin with a dot stay hidden. Change the link to start this note.",
  unsaved:
    "A note could not be saved. Close the window again to leave without it.",
  noSearch: "The search could not be loaded. Try again.",
  deleted: {
    failed: (title: string, why: string) => `${title} was not deleted. ${why}`,
    before: (title: string) => `${title} is not here any more.`,
    done: (title: string) => `${title} is in the trash.`,
    elsewhere: (title: string) =>
      `${title} is back, but its folder is gone. Look for it in Files.`,
    renamed: (title: string, now: string) =>
      `${title} is back as ${now}, because another note has its name now.`,
    notThere: (title: string) => `${title} is not in the trash any more.`,
    still: (title: string, why: string) =>
      `${title} is still in the trash. ${why}`,
  },
  move: {
    title: "Move note",
    folder: "Folder",
    choose: "Choose a folder",
    noFolder: "This notebook has no other folder. You can add one in Files.",
    tooMany: (count: number) =>
      `${links(count)} would have to change, too many for one move. They may stop working.`,
    unchecked:
      "Links will not change, because you cannot open the whole notebook.",
    will: (count: number, shared: boolean) =>
      `${links(count)} will change${shared ? ", also in those of other people" : ""}, so that they still work.`,
    broken: "Links in these notes may stop working:",
    more: (count: number) => `and ${String(count)} more`,
    only: "Move only the note",
    move: "Move",
    /** `changed` and `broken`: in how many notes links changed or may not work. */
    done: (title: string, folder: string, changed: number, broken: number) =>
      [
        `${title} is in ${folder} now.`,
        ...(changed ? [`${links(changed)} changed.`] : []),
        ...(broken ? [`${links(broken)} may not work.`] : []),
      ].join(" "),
    unsaved: (title: string, folder: string) =>
      `${title} is still in ${folder}, because some text is not saved yet.`,
    back: (title: string, broken: number) =>
      `${title} is back. ${links(broken)} may not work.`,
    still: (title: string, folder: string, why: string) =>
      `${title} is still in ${folder}. ${why}`,
  },
  tags: {
    title: "Tags",
    all: "Show all notes",
    with: (tag: string) => `Notes with #${tag}`,
    none: "No note here has this tag.",
    one: (tag: string, count: number) => `#${tag}, ${notes(count)}`,
  },
  find: {
    placeholder: "Name or words in the text",
    label: "Name of the note or words in its text",
    inText: "In the text",
    noNotes: "No notes yet.",
    failed: "The text of the notes could not be searched.",
    best: "Only the best matches are shown. Add a word to find others.",
    maybe: "There may be more notes with these words. Add a word to find them.",
    nothing: (words: string) => `No note with “${words}” in its name or text.`,
    searching: "Searching the text…",
  },
  books: {
    label: "Notebooks",
    home: "Home",
    new: "New notebook",
    newMenu: "New notebook…",
    create: "Create",
    folder: "Use a folder as notebook",
    folderMenu: "Use a folder as notebook…",
    folderAbout:
      "Its Markdown files show in Notes. Nothing in the folder changes.",
    use: "Use this folder",
    notOpened: "This folder could not be opened.",
    openOne: "Open the folder you want to use.",
    /** `name` is missing while no folder is open. */
    readOnly: (name?: string) => `You can't change ${name ?? "this folder"}.`,
    shareMenu: "Share this notebook…",
    share: (name?: string) => `Share ${name ?? "notebook"}`,
    removeMenu: "Remove this notebook…",
    remove: "Remove notebook",
    removeAsk: (name: string) => `Remove the notebook ${name}?`,
    removeAbout: (shared: boolean) =>
      `The folder and all its notes stay in Files.${shared ? " The notebook is removed for everyone who can see it." : ""} You can use the folder as a notebook again at any time.`,
  },
};

export type NotesTexts = typeof window;
