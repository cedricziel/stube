import type { Activity } from "../api.ts";

const DID: Record<Activity["type"], string> = {
  Create: "created",
  Update: "changed",
  Move: "moved",
  Delete: "trashed",
  Add: "restored",
  Remove: "removed",
};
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
    move: "The dialog for moving",
    paperwork: "Add paperwork",
    preview: "The folder preview",
    bills: "Private bills",
    requests: "File requests",
    export: "The folder export",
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
    noAdding: (folder: string) =>
      `You don't have permission to add files to ${folder}.`,
    noAddingNow: (folder: string) =>
      `You no longer have permission to add files to ${folder}.`,
    gone: (folder: string) => `${folder} no longer exists.`,
    noAccess: (folder: string) => `You no longer have access to ${folder}.`,
    unchecked: (folder: string) => `${folder} could not be checked. Try again.`,
  },
  /** What failed, the one item by name or how many, and the server's own words if it answered. */
  failed: (
    name: string | undefined,
    count: number,
    how: "moved" | "copied",
    why: string | undefined,
  ) =>
    `${count === 1 ? (name ?? "One item") : items(count)} could not be ${how}: ${why ?? "the connection failed"}`,
  move: {
    title: "Move to…",
    from: (name: string | undefined, count: number, folder: string) =>
      `${what(name, count)} from ${folder}`,
    choose: "Choose a folder to move to.",
    notItem: (name: string) => `You don't have permission to move ${name}.`,
    notInto: (folder: string) =>
      `You don't have permission to add items to ${folder}.`,
    here: "Move here",
  },
  details: {
    close: "Close details",
    kind: "Kind",
    type: "Type",
    scan: "Scan",
    status: "Status",
    unavailable: "Unavailable",
  },
  activity: {
    title: "Recent activity",
    /** `item` is unset for the item shown, and null for one whose name is not known. */
    said: (
      who: string | undefined,
      did: Activity["type"],
      item: string | null | undefined,
    ) =>
      `${who ?? "Someone"} ${DID[did]} ${item === undefined ? "it" : (item ?? "an item")}`,
  },
  link: {
    title: "Link",
    about: (folder: boolean) =>
      `Opens this ${folder ? "folder" : "file"} for people who are signed in and can already see it. Copying it does not share it or give anyone access.`,
    copy: "Copy link",
    copied: "Link copied.",
    notCopied: "The link could not be copied. Select it and copy it yourself.",
    to: (name: string) => `Link to ${name}`,
  },
  download: {
    folder: "Download folder",
    failed: (name: string) => `${name} could not be downloaded.`,
    signedOut: "You are signed out. Sign in again to download it.",
    gone: "It was removed, or you no longer have access to it.",
    busy: "Too many requests. Try again in a moment.",
    /** Any other reason, in the server's own words. */
    other: (why: string) => why,
    started: "Your browser takes care of the download.",
    startedFolder:
      "Your browser takes care of the download. The folder comes as a ZIP.",
    saved: "ZIP saved.",
    /** A file on a mounted folder, whose content a link cannot read. */
    notFromLink: "Can't be downloaded from this link",
  },
  /** Who else sees an item. The numbers say how far: 1 household members, 2 guests too. */
  sharing: {
    loading: "Loading sharing",
    household: { 1: "Household members", 2: "Everyone at home" },
    someone: "Someone",
    with: (names: readonly string[]) =>
      `Shared with ${new Intl.ListFormat("en").format(names)}`,
    link: "Anyone with the link",
    space: {
      1: "Household members can see what's in here",
      2: "Everyone at home can see what's in here",
    },
    /** `also`: the line has already said who sees the whole space. */
    folder: (who: string | 1 | 2, others: number, also: boolean) => {
      const name =
        who === 1 ? "household members" : who === 2 ? "everyone at home" : who;
      const more =
        others === 0
          ? ""
          : ` and ${String(others)} ${others === 1 ? "other" : "others"}`;
      return `${also ? "Also" : "Everything in here is"} shared with ${name}${more}`;
    },
    linked: (also: boolean): string =>
      also
        ? "Anyone with the link can see it"
        : "Anyone with the link can see what's in here",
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
  /** Reading the words in scanned PDFs, for the household. */
  scans: {
    title: "Read scans",
    about:
      "Search also finds scanned PDFs by the German or English words printed on them. Turning this off erases the words already read; your files stay as they are. It applies to everyone in the household.",
    loading: "Loading the setting",
    on: "Reading is on. Scans are read in the background.",
    off: "Reading is off. The words already read are being erased.",
    /** `null`: the server gave no answer. */
    notSaved: (why: string | null) =>
      why === null
        ? "Not saved. Check your connection and try again."
        : `Not saved: ${why}`,
  },
  note: {
    discardFirst: "Discard this draft before starting another note.",
  },
};

export type FrameTexts = typeof frame;
