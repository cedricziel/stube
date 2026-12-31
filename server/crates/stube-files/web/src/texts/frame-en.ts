const items = (count: number): string =>
  count === 1 ? "1 item" : `${String(count)} items`;
/** One item by its name, or how many. */
const what = (name: string | undefined, count: number): string =>
  count === 1 ? (name ?? "1 item") : items(count);

/** The window of Files around its lists: toolbar, menus, dialogs and messages, in English. */
export const frame = {
  loading: "Loading",
  tryAgain: "Try again",
  cancel: "Cancel",
  back: "Back",
  upFolder: "Up a folder",
  tools: {
    view: "View",
    more: "More",
    add: "Add",
    upload: "Upload",
    openWith: "Open with",
    search: "Search files",
    details: "Details",
    list: "Show as list",
    grid: "Show as grid",
    newFolder: "New folder",
    newNote: "New note",
    uploadFiles: "Upload files",
    uploadFolder: "Upload folder",
    paperwork: "Add paperwork",
    preview: "Preview Nextcloud folder",
    offlineNote: "Edit offline note",
    editNote: "Edit note",
    resumeNote: "Resume note",
    bills: "Private bills",
    requests: "File requests",
    scans: "Read scans",
    exportFolder: "Export folder…",
    download: "Download ZIP",
  },
  /** A page of its own that did not open, by what its button says. */
  pages: {
    paperwork: "Add paperwork",
    preview: "The folder preview",
    bills: "Private bills",
    requests: "File requests",
    unopened: (page: string) =>
      `${page} could not be opened. Check the connection and try again.`,
  },
  dialogs: {
    create: "Create",
    write: "Write note",
    rename: "Rename",
  },
  /** Below the list. */
  summary: {
    items: (count: number, more: boolean) =>
      `${String(count)}${more ? "+" : ""} ${count === 1 && !more ? "item" : "items"}`,
    selected: (count: number) => `${String(count)} selected`,
    gathering: (count: number) => `Loading all items, ${String(count)} so far`,
    trashing: (count: number) => `Moving ${String(count)} items to the trash`,
  },
  actionsFor: (name: string | undefined, count: number) =>
    `Actions for ${name ?? `${String(count)} items`}`,
  previewOf: (name: string) => `Preview of ${name}`,
  unopened: (name: string) => `${name} could not be opened.`,
  unsorted: "The folder could not be sorted.",
  noHome: {
    title: "No home folder",
    detail: "This account has no home folder in this household.",
  },
  unread: {
    title: "Files could not be loaded",
    detail: "Check your connection and try again.",
    saves: "Could not load earlier saves.",
    paperwork: "Could not load sender, date and amount.",
  },
  /** Why a folder takes nothing. */
  refused: {
    noFolder: "Open a folder to upload into it.",
    viewOnly: (folder: string) => `You can only view ${folder}.`,
    external: (name: string) =>
      `${name} is on an external disk, which is read-only here.`,
    /** Several items, or one whose name is not known. */
    externalItems: (one: boolean) =>
      `${one ? "This item is" : "These items are"} on an external disk, which is read-only here.`,
    searching: "Close the search to add files to a folder.",
    already: "These items are already in this folder.",
    intoItself: (move: boolean) =>
      `A folder cannot be ${move ? "moved" : "copied"} into itself.`,
    noLonger: "The selected items are no longer in this folder.",
  },
  added: {
    copy: (name: string) => `Saved a separate copy as ${name}.`,
    notCreated: (names: string) => `${names} could not be created.`,
    notRead: (names: string) => `${names} could not be read.`,
    noneRead: "The files could not be read.",
  },
  created: {
    hidden: (name: string) =>
      `${name} was created. Hidden items are not shown here.`,
    notListed: (name: string) =>
      `${name} was created, but the list could not be refreshed.`,
    further: (name: string) =>
      `${name} was created. It is further down the list.`,
  },
  renamed: {
    hidden: (name: string) =>
      `${name} is hidden now. Hidden items are not shown here.`,
    further: (name: string) => `${name} is further down the list now.`,
  },
  trashed: (name: string | undefined, count: number) =>
    `${what(name, count)} moved to the trash.`,
  notTrashed: (count: number) =>
    `${items(count)} could not be moved to the trash.`,
  moved: (
    name: string | undefined,
    count: number,
    folder: string | undefined,
  ) => `${what(name, count)} moved to ${folder ?? "this folder"}.`,
  copied: (
    name: string | undefined,
    count: number,
    folder: string | undefined,
  ) => `${what(name, count)} copied to ${folder ?? "this folder"}.`,
  /** On the clipboard, to paste in another folder. */
  cut: (name: string | undefined, count: number) =>
    `${what(name, count)} cut. Open a folder and paste to move ${count === 1 ? "it" : "them"}.`,
  copy: (name: string | undefined, count: number) =>
    `${what(name, count)} copied. Open a folder and paste to add a copy.`,
  note: {
    discardFirst: "Discard this draft before starting another note.",
    badName: "Invalid name",
    badNameAbout: "A name can't contain / or \\.",
  },
};

export type FrameTexts = typeof frame;
