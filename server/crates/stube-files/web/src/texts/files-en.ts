/** What the window of Files says about its lists, its places and its search, in English. */
export const files = {
  places: {
    title: "Places",
    /** A person's own space, which has no name. */
    home: "Home",
    /** The whole space of somebody else, with their name when it is known. */
    filesOf: (owner?: string | null) =>
      owner ? `${owner}'s files` : "Shared files",
    shared: "Shared with me",
    paperwork: "Paperwork",
    trash: "Trash",
    mounts: "Mounts",
  },
  /** A short kind, as Details and a screen reader say it. */
  kinds: {
    folder: "Folder",
    image: "Image",
    audio: "Audio",
    video: "Video",
    pdf: "PDF",
    text: "Text",
    file: "File",
  },
  columns: {
    name: "Name",
    modified: "Modified",
    size: "Size",
    shared: "Shared",
  },
  /** The heading of a column, for a screen reader. */
  sortBy: {
    name: "Sort by name",
    modified: "Sort by modified",
    size: "Sort by size",
  },
  /** Each sort in a menu, and what the active one says of its direction. */
  sorts: {
    name: { label: "Sort by name", up: "A to Z", down: "Z to A" },
    modified: {
      label: "Sort by date modified",
      up: "oldest first",
      down: "newest first",
    },
    size: {
      label: "Sort by size",
      up: "smallest first",
      down: "largest first",
    },
  },
  /** Whether the words on a scan were read. */
  scan: {
    waiting: "Waiting to be read",
    read: "Read. Search finds its words",
    partial: "Partly read. Search finds the words of some pages",
    "no-words": "No words found",
    failed: "Could not be read. Search finds it by name",
    off: "Not read. Reading scans is off",
  },
  folder: {
    empty: "This folder is empty",
    hint: "Files you add here appear in this list.",
    holdsNothing: "Empty",
    holds: (count: string, one: boolean) =>
      `${count} ${one ? "item" : "items"}`,
  },
  shared: {
    untitled: "Untitled",
    by: (who: string) => `Shared by ${who}`,
    withYou: "Shared with you",
    edit: "Can edit",
    view: "Can view",
    none: "Nothing is shared with you",
    noneAbout: "Files and folders others share with you appear here.",
  },
  trash: {
    trashed: (date: string) => `Trashed ${date}`,
    none: "The trash is empty",
    noneAbout: "Deleted files stay here until the household's retention ends.",
  },
  actions: {
    open: "Open",
    /** The key that moves to Trash, as it is printed on the keyboard. */
    deleteKey: "Delete",
    openWith: (app: string) => `Open with ${app}`,
    details: "Details",
    move: "Move to…",
    rename: "Rename",
    trash: "Move to trash",
    cancel: "Cancel",
  },
  search: {
    label: "Search files",
    placeholder: "Part of a name, or words in a file",
    close: "Close search",
    /** Said for a folder whose name is not known. */
    here: "this folder",
    onlyIn: (folder: string) => `Only in ${folder}`,
    title: "Search your files",
    about: (folder: string | null) =>
      `Type part of a name, or words from inside a file${folder === null ? "" : `, to search in ${folder}`}.`,
    short: "Keep typing",
    shortAbout: (least: number) => `Type at least ${String(least)} characters.`,
    searching: "Searching",
    results: "Search results",
    /** How many there are, for a screen reader; `more`: there may be others. */
    count: (count: number, more: boolean) =>
      count === 0
        ? "No results"
        : `${String(count)}${more ? " or more" : ""} ${count === 1 ? "result" : "results"}`,
    none: (text: string) => `No files match “${text}”`,
    noneWord: "Try a whole word or at least three letters.",
    noneIn: (folder: string) =>
      `Only ${folder} was searched. Switch off the limit to search all files.`,
    noneAbout: "Check the spelling, or try fewer words.",
    showIn: (name: string) => `Show ${name} in its folder`,
    more: "Show more",
    moreUnread: "More results could not be loaded.",
    tryAgain: "Try again",
  },
};

export type FilesTexts = typeof files;
